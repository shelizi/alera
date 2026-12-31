//! Experimental Alera desktop shell powered by native GPUI without Flutter.
mod editor_ui;
mod native_action_dialog_ui;
mod native_agent_context_ui;
mod native_agent_quota_ui;
mod native_branch_picker_ui;
mod native_branch_range_ui;
mod native_compared_file_ui;
mod native_components;
mod native_diagram_preview_ui;
mod native_editor_host_ui;
mod native_explorer_files_ui;
mod native_explorer_list_ui;
mod native_explorer_menu_ui;
mod native_explorer_tooltip;
mod native_file_icons;
mod native_git_changes_ui;
mod native_git_commit_form_ui;
mod native_git_commit_ops_ui;
mod native_git_compare_find_ui;
mod native_git_compare_viewport;
mod native_git_conflict_ui;
mod native_git_favorites_ui;
mod native_git_file_compare_ui;
mod native_git_graph_center_ui;
mod native_git_graph_compare_ui;
mod native_git_graph_menu_ui;
mod native_git_graph_operations_ui;
mod native_git_graph_rows_ui;
mod native_git_graph_sidebar_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
mod native_git_graph_workbench_smoke;
mod native_git_history_sidebar;
mod native_git_ref_menu_ui;
mod native_git_repository_ui;
mod native_git_stash_ui;
mod native_git_working_boundary_ui;
mod native_markdown_preview_ui;
mod native_markdown_view;
mod native_merge_resolution_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
mod native_render_metrics;
mod native_resource_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
mod native_terminal_select_smoke;
mod native_working_diff_ui;
mod native_web_preview_ui;
mod native_web_preview_tabs_ui;
mod web_preview_tabs;
use native_git_commit_ops_ui::GraphCommitTarget;
use native_git_graph_operations_ui::WorkspaceBranch;
use native_git_ref_menu_ui::GraphRefTarget;
mod dashboard_lane_ui;
#[path = "../../rust/src/api/keep_alive.rs"]
mod keep_alive_backend;
mod native_account_mobile_ui;
mod native_ai_assist_settings_ui;
mod native_archive_sweep_ui;
mod native_automations_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
mod native_chat_cover_smoke;
mod native_chat_file_spot_ui;
mod native_chat_file_ui;
mod native_chat_review_ui;
mod native_command_palette_ui;
mod native_detached_editor_ui;
mod detached_web_preview_tab;
mod native_detached_web_preview_ui;
mod native_detached_terminal_ui;
mod native_diagnostics;
mod native_diagnostics_ui;
#[cfg(windows)]
mod native_document_preview_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
mod native_dropped_files_smoke;
mod native_dropped_files_ui;
mod native_editor_requests_ui;
mod native_execution_plans_ui;
mod native_external_editor_ui;
mod native_external_terminal_ui;
mod native_git_graph_ui;
mod native_global_agents_ui;
mod native_history_sync_ui;
mod native_host_pins_ui;
mod native_host_title_ui;
#[path = "native_scratch_title_ui.rs"]
mod native_scratch_title_ui;
mod native_keep_alive_ui;
mod native_keyboard_settings_ui;
mod native_lead_settings_ui;
mod native_local_dictation_ui;
mod native_management_agent_ui;
mod native_mcp_editor_ui;
mod native_microphone;
mod native_peer_access_ui;
mod native_popup_ui;
mod native_powershell_ui;
mod native_privacy_support_ui;
mod native_private_cloud_ui;
mod native_project_sidebar_modal_ui;
mod native_project_sidebar_ui;
mod native_projects_sidebar_chrome;
mod native_projects_sidebar_render;
mod native_pull_request_ui;
mod native_quick_open_ui;
mod native_quota_settings_ui;
mod native_remote_dictation_ui;
mod native_remote_hosts_ui;
mod native_review_links;
mod native_room_agents_ui;
mod native_runtime_host_ui;
mod native_runtime_quit_ui;
mod native_semantic_navigation_ui;
mod native_settings_agent_profiles_ui;
mod native_settings_agents_ui;
mod native_settings_catalog_ui;
mod native_settings_reset_ui;
mod native_settings_resource_layout;
mod native_settings_row;
mod native_settings_ui;
mod native_shared_settings_ui;
mod native_sidebar_agent_icons;
mod native_sidebar_fold_ui;
mod native_sidebar_sleep_ui;
mod native_sidebar_tab_order_ui;
mod native_sidebar_view_options;
mod native_skill_install_ui;
mod native_spinner;
mod native_status_bar;
mod native_tab_file_actions;
mod native_terminal_attachments_ui;
mod native_terminal_create_queue_ui;
mod native_terminal_driver_ui;
mod native_terminal_engine_ui;
mod native_terminal_grid_ui;
mod native_terminal_links_ui;
mod native_terminal_model_ui;
mod native_terminal_paste_ui;
mod native_terminal_session_state_ui;
mod native_terminal_tab_strip_ui;
mod native_terminal_toolbar_ui;
mod native_terminal_tools_ui;
mod native_text_action_settings_ui;
mod native_text_references;
mod native_toast_ui;
#[cfg(windows)]
mod native_tray;
mod native_ui_icons;
mod native_ui_language;
mod native_ui_theme;
mod native_updates_ui;
mod native_whisper_models_ui;
mod native_workbench_search_render;
mod native_workbench_shortcuts;
mod native_workbench_terminal_render;
mod workbench_idle_timers;
mod native_workbench_window_setup;
mod native_workspace_directory_ui;
mod native_workspace_replace_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
mod native_workspace_switch_smoke;
mod native_workspace_unsaved_files_ui;
mod native_worktree_progress_ui;
mod native_worktree_removal_dialog_ui;
mod pasted_picture;
mod quick_open_ui;
mod win_ime;
use alera_gpui_desktop::sidebar_manual_order::SidebarReorderHoldGate;
use native_explorer_list_ui::{ExplorerListContext, ExplorerListRows};
use native_history_sync_ui::AgyAccountEdit;
use native_project_sidebar_ui::{
    SidebarOrderDrag, SidebarOrderKind, SidebarPathDrag, SidebarRoomDrag,
};

// GPUI Kit re-exports its pinned GPUI runtime. Use a single version of all
// GPUI types throughout Native instead of mixing gpui 0.2.x and gpui-pre.
extern crate gpui_kit as gpui;

use alera_core::git::{prepare_staged_commit_prompt, GitStagedCommitPrompt};
use alera_gpui_desktop::agent_navigation_queue::{
    exact_navigation_focus_matches, AgentNavigationQueue, AgentNavigationSource,
};
use alera_gpui_desktop::agent_profiles::{
    matching_agent_handle, AgentProfileRow, LaunchedAgentTab,
};
use alera_gpui_desktop::agent_status_notifications::{
    enabled_notice_sessions, validated_agent_navigation_pane_target,
    validated_agent_navigation_target, AgentNavigationTarget, AgentNotificationDelivery,
    AgentNotificationPolicy,
};
use alera_gpui_desktop::agent_status_visual::AgentVisualState;
#[cfg(windows)]
use alera_gpui_desktop::agent_windows_notifications::WindowsAgentToastPresenter;
use alera_gpui_desktop::ai_commit_bridge::{
    is_commit_suggestion_target_current, GeneratedAiCommit,
};
use alera_gpui_desktop::editor::EditorDraftStore;
use alera_gpui_desktop::editor_tabs::{EditorTabs, SaveAllReport, MAX_EDITOR_TABS};
use alera_gpui_desktop::explorer_drag::ExplorerDragBatch;
use alera_gpui_desktop::explorer_git_badges::ExplorerGitBadges;
use alera_gpui_desktop::explorer_ops::{
    ExplorerClipboardBatch, ExplorerClipboardMode, ExplorerDeleteBatch, ExplorerFiles,
};
use alera_gpui_desktop::explorer_selection::{ExplorerMultiSelection, ExplorerNavigation};
use alera_gpui_desktop::explorer_visibility::ExplorerVisibilityOptions;
use alera_gpui_desktop::file_search::WorkspaceFileIndex;
use alera_gpui_desktop::git_actions::{
    GitActions, GitAmendPreview, GitCommitApplyKind, GitGraphArchiveSource,
    GitGraphCommitOperation, GitGraphCommitPlan, GitGraphNamedOperation, GitGraphRefMutation,
    GitGraphWorkingOperation, GitGraphWorkingPlan,
};
use alera_gpui_desktop::git_branch_compare::{
    open_compared_original_snapshot, BranchFileComparison, CompareDirection, ComparisonBasis,
};
use alera_gpui_desktop::git_compare_tabs::GitFileCompareTabs;
use alera_gpui_desktop::git_comparison_discovery::{
    ComparisonIntent, DiscoveryQueue, DiscoveryRequest,
};
use alera_gpui_desktop::git_file_interop::{preferred_visible_selection, selected_worktree_paths};
use alera_gpui_desktop::git_graph_render::{
    GraphViewportEntry, GraphViewportProjection, PreparedGitGraph, PreparedGitGraphRow,
};
use alera_gpui_desktop::git_graph_search::{GitGraphSearch, GitRefLookup};
use alera_gpui_desktop::git_history::{
    GitBranchRow, GitGraphBoundary, GitGraphBoundaryKind, GitHistoryOptions, GitHistorySnapshot,
    GitMergedBranchVisibility, HISTORY_PAGE_STEP, MAX_HISTORY_PAGE,
};
use alera_gpui_desktop::git_inspect::{
    git_history_file_filter, read_all_changes_diff, status_first_primary_action, GitChangeArea,
    GitMetadataQueue, GitMetadataRead, GitPrimaryAction, GitRefreshGate, GitSnapshot, MAX_CHANGES,
};
use alera_gpui_desktop::git_inspect::{read_file_diff_page, read_file_diff_page_for_area};
use alera_gpui_desktop::git_original_tabs::GitOriginalTabs;
use alera_gpui_desktop::git_sidebar_layout::{
    layout_git_sidebar, section_actions, section_keys, FolderKey, GitDiscardSelection,
    GitSidebarEntry, GitSidebarGroupMode, GitSidebarOptions, GitSidebarSelectionItem,
    GitSidebarViewMode, SectionKey,
};
use alera_gpui_desktop::git_watch::GitWatchService;
use alera_gpui_desktop::git_working_diff_tabs::WorkingDiffTabs;
use alera_gpui_desktop::history_sync_bridge::{
    AgyAccountsSnapshot, HistorySyncAccount, HistorySyncMode, HistorySyncSnapshot,
};
use alera_gpui_desktop::host_tab_pins::{
    host_pin_owner_coverage, host_pin_query_workspaces, HostPinOwnerCoverage, HostTabPinSnapshot,
};
use alera_gpui_desktop::local_agent_detection::{
    classify_agent_profile_launch_failure, detect_installed_agent_clis, InstalledAgentCli,
};
use alera_gpui_desktop::managed_choice_discovery::{
    discover_choices, discovery_arguments, ManagedChoiceKind,
};
use alera_gpui_desktop::mcp_ui_bridge::{
    matching_host_tab_handle, native_mcp_file_open_requires_new, NativeMcpUiBridge,
    NativeMcpUiCommand, NativeMcpUiEvent,
};
use alera_gpui_desktop::mcp_workspace_creation::HostManagedWorkspaceRequest;
use alera_gpui_desktop::model::WorkbenchModel;
use alera_gpui_desktop::native_i18n::{tr, tr_message, UiLocale};
use alera_gpui_desktop::native_modal::NativeModalSize;
use alera_gpui_desktop::native_settings::{
    NativeSettings, NativeSettingsStore, NativeSidebarLayout,
};
use alera_gpui_desktop::project_search::{ContentSearchOptions, SearchPathFilters};
use alera_gpui_desktop::project_tree::{
    collect_project_tree_with_snapshot, reconcile_sidebar_on_workspace_switch,
    sidebar_workspaces_for_group, ProjectTreeGroup, SidebarSearch,
};
use alera_gpui_desktop::runtime_bridge::{
    AgentHookSettingsSnapshot, HostProjectConfigOrigin, HostWorkspaceTabRecord,
    ProjectRemovalPreview, RuntimeCliBridge,
};
use alera_gpui_desktop::runtime_catalog::{RuntimeCatalog, SidebarCatalogIndex};
use alera_gpui_desktop::session::{
    PendingHostCreate, PreviewSessionStore, TerminalLayout, TerminalLayoutTab,
};
use alera_gpui_desktop::shown_places::{Place, ShownPlaces};
use alera_gpui_desktop::sidebar_manual_order::{
    order_project_groups, SidebarOrderPrefs, SidebarSortContext,
};
use alera_gpui_desktop::terminal::{
    encode_terminal_key, encode_terminal_key_event_on_screen,
    encode_terminal_key_release_on_screen, is_terminal_select_all_shortcut,
    is_terminal_selection_copy_shortcut, raw_key_reply_may_drain,
    resolve_registered_host_workspace_path, select_registered_host_workspace,
    terminal_clipboard_payload_on_screen, terminal_focus_payload, terminal_key_dispatch,
    terminal_pointer_route, terminal_preview_pointer_route, TerminalAutoResizeGate,
    TerminalClipboardShortcut, TerminalCreateFlow, TerminalCreateTick, TerminalDock,
    TerminalKeyDispatch, TerminalKeyReleaseGate, TerminalLineSelection, TerminalPointerAction,
    TerminalPointerButton, TerminalPointerCapture, TerminalPointerRoute, TerminalPointerSample,
    TerminalPollCadence, TerminalPollGate, TerminalResizeOutcome, TerminalSession,
    TerminalTabContextTarget, TerminalViewMode,
};
use alera_gpui_desktop::terminal_panes::{TerminalPaneLayout, TerminalSplitDirection};
use alera_gpui_desktop::terminal_stream_bridge::{
    terminal_stream_views_need_restart, NativeTerminalStreamBridge, StreamViewUpdate,
    TerminalStreamRetryGate,
};
use alera_gpui_desktop::visual_tokens::{
    clamp_context_sidebar_width, clamp_projects_sidebar_width, context_sidebar_expanded,
    mixed_pane_content_heights, primary_inner_terminal_render_size, projects_area_width, ACTIVE,
    AGENT_BLOCKED, AGENT_DONE, AGENT_WAITING, BG, BORDER, BORDER_ACTIVE, EDITOR_TOOLBAR_HEIGHT,
    ELEVATED, MUTED, PANEL, PROJECTS_COLLAPSED_WIDTH, RESIZE_CHROME, SECTION_HEADER_HEIGHT,
    SIDEBAR_RESIZE_HANDLE_WIDTH, STATUS_BAR_HEIGHT, TAB_ATTENTION_DOT_SIZE, TAB_STRIP_HEIGHT,
    TAB_STRIP_LEADING_PADDING, TERMINAL_INNER_SPLIT_HEADER_HEIGHT, TEXT, TOOLBAR,
};
use alera_gpui_desktop::vt_screen::StyledRow;
use alera_gpui_desktop::workbench_layout_store::{
    outside_layout_key, outside_path_from_layout_key, scratch_layout_key, SavedWorkbenchAxis,
    SavedWorkbenchHostTab, SavedWorkbenchLayoutV1, SavedWorkbenchPane, SCRATCH_EDITOR_KEY_PREFIX,
    WORKBENCH_LAYOUT_VERSION,
};
use alera_gpui_desktop::workbench_panes::{
    is_open_beside_chord, plan_open_beside, primary_pinned_row_visible, OpenBesidePlan,
    PaneAttachGuard, PaneAxis, PaneDirection, PaneSlot, TabShortcut, WorkbenchPaneLayout,
};
use alera_gpui_desktop::workbench_tabs::{
    WorkbenchTab, WorkbenchTabIdentity, WorkbenchTabKind, WorkbenchTabs,
};
use alera_gpui_desktop::workspace_sidebar_order::order_worktree_rows_indexed;
use alera_gpui_desktop::workspace_tree::WorkspaceTree;
use alera_gpui_desktop::worktree_content_search::{
    content_directory_keys, content_display_rows, content_file_key, search_worktree_contents,
    search_worktree_contents_with_filters, worktree_hit_requires_switch, ContentDirectoryKey,
    ContentDisplayRow, ContentFileKey, WorktreeContentMatch, WorktreeContentScope,
    GROUPED_CONTENT_ROW_HEIGHT,
};
use alera_gpui_desktop::worktree_manager::{
    matching_branch_worktree, WorktreeEntry, WorktreeManager, WorktreeReadSnapshot,
};
use editor_ui::{bind_editor_keys, NativeEditor};
use gpui::{
    actions, div, prelude::*, px, rgb, size, App, Bounds, Context, Entity, Focusable, KeyBinding,
    PathPromptOptions, ScrollHandle, UniformListScrollHandle, Window, WindowBounds, WindowOptions,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::{
    button::ButtonGroup,
    resizable::{resize_handle, HandleEdge},
    Disableable as _, Selectable as _, Sizable as _,
};
use native_components::{icon, icon_button, UiIcon};
use native_review_links::repository_pull_requests_url;
use native_text_references::{identifier_at_cursor, is_whole_identifier_hit};
use native_ui_icons::{explorer_file_icon_element, sidebar_icon_button, tab_close_button};
use native_ui_language::ui_locale;
use quick_open_ui::QuickOpenInput;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Share the exact 16px Classic brand mark across native re-renders without
/// allocating or decoding the bundled PNG anew on every workbench update.
fn classic_brand_logo() -> Arc<gpui::Image> {
    static LOGO: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../../assets/logo/alera-logo-white.png").to_vec(),
        ))
    })
    .clone()
}

actions!(
    alera_gpui_workbench,
    [
        ReloadWorkbenchDocument,
        CloseWorkbenchSplit,
        SplitWorkbenchRight,
        SplitWorkbenchDown,
        OpenWorkbenchSettings,
        OpenCommandPalette,
        AddWorkbenchProject,
        CreateWorkbenchWorkspace,
        OpenWorkspaceExternalEditor,
        FindInTerminal,
        ToggleTerminalComposer,
        ToggleProjectsSidebar,
        ToggleManagementAgent,
        ToggleManagementAgentAnywhere,
        NavigateWorkspaceBack,
        NavigateWorkspaceForward,
        NextMixedTab,
        PreviousMixedTab,
        CloseMixedTab,
        NewWorkbenchTerminal,
        ToggleAgentDashboard,
        SelectMixedTab1,
        SelectMixedTab2,
        SelectMixedTab3,
        SelectMixedTab4,
        SelectMixedTab5,
        SelectMixedTab6,
        SelectMixedTab7,
        SelectMixedTab8,
        SelectMixedTab9,
        ToggleFileSearch,
        ToggleContentSearch,
        ReplaceInFiles,
        OpenGlobalAgentHistory,
        RunContentSearch,
        FindTextReferences,
        GoToDefinition,
        GoToImplementation,
        ExplorerCopy,
        ExplorerCut,
        ExplorerPaste,
        GitCopyFiles,
        GitCutFiles,
        GitPasteFiles,
        ExplorerSelectAll,
        ExplorerRename,
        ExplorerDelete,
        ExplorerRefresh,
        ExplorerUp,
        ExplorerDown,
        ExplorerFirst,
        ExplorerLast,
        ExplorerOpen,
        ExplorerPreview,
        ExplorerNewFile,
        ExplorerNewFolder,
        ConflictNextDifference,
        ConflictPreviousDifference,
        ConflictToggleContext
    ]
);

/// Deliberately small desktop shell: terminal first, basic editor on demand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CenterView {
    #[default]
    Terminal,
    Editor,
}

#[derive(Clone)]
struct TerminalTabDrag {
    handle: String,
    workspace_generation: u64,
    /// The drag must never select a newer Host tab that recycled this handle.
    target: Option<TerminalTabContextTarget>,
}

struct TerminalTabDragPreview {
    label: String,
}

#[derive(Clone)]
struct MixedTabDrag {
    identity: WorkbenchTabIdentity,
    workspace_generation: u64,
}

impl gpui::Render for TerminalTabDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        div()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(BORDER))
            .px_3()
            .py_1()
            .text_sm()
            .child(self.label.clone())
    }
}

#[derive(Clone, Debug)]
enum GitUiAction {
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
enum GitSourceControlMenuAction {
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

/// Explicit, inert selectors for Classic's History Tab branch perspective.
/// A ref is accepted only when it still exists in the current Git snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
enum GitGraphCenterPerspective {
    Current,
    AllBranches,
    Favorites,
    Branch { name: String, remote: bool },
}

/// Inert search selector: typed text only filters enumerated Git refs. It is
/// never interpreted as a Git command, revspec, checkout or branch writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GitGraphBranchPickerMode {
    Perspective,
    MergeTarget,
    Compare,
    StatusSwitch,
    SourceControl,
}

impl GitGraphBranchPickerMode {
    fn local_inventory(self) -> bool {
        matches!(self, Self::StatusSwitch | Self::SourceControl)
    }

    fn allows_favorites(self) -> bool {
        self.local_inventory() || self == Self::Perspective
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExplorerAction {
    NewFile,
    NewFolder,
    Rename,
    Duplicate,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GitChangeMenuAction {
    History,
    CompareLatestRevision,
    CompareWithBranch,
    AddToGitIgnore,
    Original,
    OpenWorkingFile,
    OpenWorkingFileBeside,
    OpenExternal,
    CopyFiles,
    CutFiles,
    PasteFiles,
    OpenDefault,
    RevealFile,
    Stage,
    Unstage,
    Discard,
    CopyPath,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MixedContextAction {
    ChangeTitle,
    GenerateTitle,
    UseAutomaticTitle,
    OpenExternalTerminal,
    DetachWindow,
    SplitRight,
    SplitDown,
    SplitLeft,
    SplitUp,
    ReloadDocument,
    OpenDefaultApplication,
    RevealFile,
    ViewFileHistory,
    CompareLatestRevision,
    CompareWithBranch,
    Focus,
    KeepOpen,
    TogglePin,
    Close,
    CloseOthers,
    CloseToRight,
    MoveLeft,
    MoveRight,
    SecondPane,
    FirstPane,
}

impl ExplorerAction {
    fn label(self) -> &'static str {
        match self {
            Self::NewFile => "New file",
            Self::NewFolder => "New folder",
            Self::Rename => "Rename",
            Self::Duplicate => "Duplicate",
            Self::Delete => "Delete",
        }
    }
}

/// Secondary Explorer actions are discoverable from one text menu instead
/// of being permanently rendered as multiple rows of tiny icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExplorerMenuAction {
    File(ExplorerAction),
    Clipboard(ExplorerClipboardMode),
    Paste,
    OpenInAlera,
    OpenInOtherPane,
    OpenDefaultApplication,
    RevealInFileManager,
    ViewCurrentGitDiff,
    CopyAbsolutePath,
    CopyRelativePath,
    CollapseFolder,
    Refresh,
    GitHistory,
    CompareLatestRevision,
    CompareWithBranch,
}

impl ExplorerMenuAction {
    fn label(self) -> &'static str {
        match self {
            Self::File(ExplorerAction::Rename) => "Rename",
            Self::File(ExplorerAction::Duplicate) => "Duplicate",
            Self::File(ExplorerAction::Delete) => "Delete",
            Self::File(ExplorerAction::NewFile) => "New file",
            Self::File(ExplorerAction::NewFolder) => "New folder",
            Self::Clipboard(ExplorerClipboardMode::Copy) => "Copy",
            Self::Clipboard(ExplorerClipboardMode::Cut) => "Cut",
            Self::Paste => "Paste",
            Self::OpenInAlera => "Open in Alera",
            Self::OpenInOtherPane => "Open in Other Pane",
            Self::OpenDefaultApplication => "Open with Default Application",
            Self::RevealInFileManager => "Show in file manager",
            Self::ViewCurrentGitDiff => "View current Git changes",
            Self::CopyAbsolutePath => "Copy path",
            Self::CopyRelativePath => "Copy relative path",
            Self::CollapseFolder => "Collapse folder",
            Self::Refresh => "Refresh",
            Self::GitHistory => "View File History",
            Self::CompareLatestRevision => "Compare With Latest Git Revision",
            Self::CompareWithBranch => "Compare With Branch...",
        }
    }
}

#[derive(Clone, Debug)]
struct ExplorerContextMenu {
    /// None means the user right-clicked empty space, not a stale selection.
    path: Option<PathBuf>,
}

/// Correlate a pending Host create RPC with the pane that initiated it.
/// The Host always owns the PTY; this only controls Native preview placement.
#[derive(Clone, Debug)]
struct PendingTerminalPane {
    request_id: u64,
    target: PaneAttachGuard,
    expected_agent_id: Option<String>,
    split_focus_window: Option<gpui::AnyWindowHandle>,
    /// Reviewed text typed once this exact terminal is attached.
    initial_command: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RightSidebarView {
    Explorer,
    Search,
    References,
    Git,
    PullRequests,
    AgentContext,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarResizeSide {
    Projects,
    Context,
}

#[derive(Clone, Copy, Debug)]
struct SidebarResizeDrag {
    side: SidebarResizeSide,
    start_x: f32,
    start_width: f32,
}

/// Editable Worktree copy row owned by the explicit Project Settings form.
/// Input contents remain private to this entity and are dropped on Cancel,
/// confirmed Save or Workspace switch, never shown in Settings search results.
struct ProjectCopyRowInputs {
    from: Entity<QuickOpenInput>,
    to: Entity<QuickOpenInput>,
    overwrite: bool,
}

struct Workbench {
    management_panel: Option<Entity<native_management_agent_ui::NativeManagementPanel>>,
    management_window: native_management_agent_ui::ManagementWindow,
    /// Bot chats in the main work area. They survive Workspace switches.
    bot_tabs: native_management_agent_ui::CenterBotTabs,
    chat_files: native_chat_file_ui::ChatFiles,
    /// It shows another worktree from the chat and changes nothing.
    read_only_view: bool,
    shown_places: ShownPlaces<WorkbenchTabIdentity>,
    model: WorkbenchModel,
    agent_context_selection: Option<(String, String, String, String)>,
    agent_context_expanded: HashSet<String>,
    agent_context_pending: HashSet<String>,
    agent_context_feedback: Option<String>,
    center_view: CenterView,
    right_sidebar_view: RightSidebarView,
    projects_sidebar_collapsed: bool,
    projects_sidebar_width: f32,
    right_sidebar_visible: bool,
    right_sidebar_width: f32,
    sidebar_resize_drag: Option<SidebarResizeDrag>,
    sidebar_save_busy: bool,
    explorer_context_menu: Option<ExplorerContextMenu>,
    show_project_management: bool,
    host_tab_closing: HashSet<(String, String, String)>,
    host_tab_close_review_pending: bool,
    tree: Option<WorkspaceTree>,
    explorer_warm_cache: alera_gpui_desktop::workspace_warm_cache::WorkspaceWarmCache,
    explorer_cache_identity:
        Option<alera_gpui_desktop::workspace_warm_cache::WorkspaceCacheIdentity>,
    explorer_watch_loading: bool,
    explorer_watch_pending: bool,
    tree_mode: bool,
    explorer_visibility: ExplorerVisibilityOptions,
    explorer_selection: Option<PathBuf>,
    explorer_multi_selection: ExplorerMultiSelection,
    /// A read-only Explorer preview can cover an editor viewport without
    /// dropping its existing dirty buffer, tab identity, or undo history.
    explorer_preview_active: bool,
    #[cfg(windows)]
    native_document_preview: native_document_preview_ui::SharedSurface,
    native_web_preview: native_web_preview_ui::SharedNativeWebPreview,
    web_preview_records: Vec<HostWorkspaceTabRecord>,
    web_preview_records_root: Option<PathBuf>,
    web_preview_detached_page: Option<(String, alera_core::web_preview::WebPreviewTarget)>,
    web_preview_workspace_id: Option<String>,
    web_preview_workspace_root: Option<PathBuf>,
    web_preview_failed_root: Option<PathBuf>,
    web_preview_host_events_started: bool,
    web_preview_navigation_started: bool,
    web_preview_mutation_request: u64,
    web_preview_loading: bool,
    web_preview_error: Option<String>,
    web_preview_request: u64,
    web_preview_address_inputs: [Entity<QuickOpenInput>; 2],
    web_preview_address_identity: [Option<String>; 2],
    web_preview_address_last_location: [Option<String>; 2],
    web_preview_prompt_open: bool,
    web_preview_prompt_pane: PaneSlot,
    explorer_keyboard_focus: gpui::FocusHandle,
    /// Persistent GPUI virtual viewport shared by the filtered/tree/flat
    /// presentations; keyboard movement can reveal an unpainted logical row.
    explorer_scroll: UniformListScrollHandle,
    explorer_filter_scroll: UniformListScrollHandle,
    explorer_clipboard: Option<ExplorerClipboardBatch>,
    explorer_drop_busy: bool,
    explorer_drop_request: u64,
    explorer_action: Option<ExplorerAction>,
    explorer_action_input: Option<Entity<QuickOpenInput>>,
    explorer_action_modal_focus: gpui::FocusHandle,
    editor: Option<Entity<NativeEditor>>,
    secondary_editor: Option<Entity<NativeEditor>>,
    detached_editor_window: Option<native_detached_editor_ui::DetachedEditorWindow>,
    detached_editor_ticket: u64,
    detached_web_preview_window: Option<native_detached_web_preview_ui::DetachedWebPreviewWindow>,
    detached_web_preview_ticket: u64,
    editor_transfer_in_progress: bool,
    editor_file_layout_snapshot: Vec<(u64, PathBuf)>,
    editor_active_layout_snapshot: Option<u64>,
    session_store: Option<PreviewSessionStore>,
    recent_workspaces: Vec<PathBuf>,
    saved_projects: Vec<PathBuf>,
    project_tree_groups: Vec<ProjectTreeGroup>,
    // One immutable generation shared with render and menu callbacks.
    runtime_catalog: Option<Arc<RuntimeCatalog>>,
    sidebar_order_prefs: Option<SidebarOrderPrefs>,
    sidebar_order_busy: bool,
    sidebar_sort_error: Option<String>,
    sidebar_reorder_hold: Arc<Mutex<SidebarReorderHoldGate>>,
    sidebar_tree_scroll: gpui_kit::base::VirtualListScrollHandle,
    sidebar_tree_scroll_query: String,
    runtime_catalog_error: Option<String>,
    project_settings_project_id: Option<String>,
    /// Explicit Settings-only selection; never changes the active workspace.
    project_settings_selected_project_id: Option<String>,
    project_settings_loading: bool,
    project_settings_error: Option<String>,
    project_settings_request: u64,
    project_settings_config: Option<serde_json::Value>,
    project_settings_source: Option<HostProjectConfigOrigin>,
    project_settings_repo_error: bool,
    project_settings_editing: bool,
    project_settings_draft_provider: Option<String>,
    project_settings_prompt_input: Entity<QuickOpenInput>,
    project_settings_copy_inputs: Vec<ProjectCopyRowInputs>,
    project_settings_setup_inputs: Vec<Entity<QuickOpenInput>>,
    project_settings_save_busy: bool,
    project_settings_save_status: String,
    project_settings_mutation_request: u64,
    sidebar_pending_action: Option<String>,
    sidebar_rename_target: Option<(String, String)>,
    sidebar_rename_input: Option<Entity<QuickOpenInput>>,
    sidebar_selected_parent: Option<(String, String)>,
    sidebar_project_remove_pending: Option<(String, ProjectRemovalPreview)>,
    sidebar_create_target: Option<(String, String)>,
    sidebar_create_input: Option<Entity<QuickOpenInput>>,
    sidebar_options_modal_focus: gpui::FocusHandle,
    sidebar_options_modal_open: bool,
    collapsed_project_roots: HashSet<PathBuf>,
    collapsed_worktree_paths: HashSet<PathBuf>,
    /// Not Active and Archived groups opened this session, by project root.
    expanded_sidebar_folds: HashSet<(
        PathBuf,
        alera_gpui_desktop::workspace_sidebar_activity::SidebarFold,
    )>,
    sidebar_view_options: native_sidebar_view_options::SidebarViewOptions,
    sidebar_back: VecDeque<PathBuf>,
    sidebar_forward: VecDeque<PathBuf>,
    project_tree_loading: bool,
    project_tree_request: u64,
    show_recent_workspaces: bool,
    sidebar_search_input: Entity<QuickOpenInput>,
    worktrees: Vec<WorktreeEntry>,
    worktree_error: Option<String>,
    worktree_loading: bool,
    worktree_busy: bool,
    // Checkout-specific deletion state survives workspace switches.
    worktree_progress: HashMap<PathBuf, alera_gpui_desktop::worktree_progress::WorktreeProgress>,
    worktree_create_input: Option<Entity<QuickOpenInput>>,
    worktree_create_root: Option<PathBuf>,
    worktree_create_from_existing: bool,
    picking_workspace: bool,
    external_workspace_launch_busy: bool,
    quick_open: Option<Entity<QuickOpenInput>>,
    command_palette: Option<native_command_palette_ui::NativeCommandPalette>,
    command_palette_ticket: u64,
    quick_open_selected_index: usize,
    quick_open_selection_query: String,
    quick_open_results_scroll: UniformListScrollHandle,
    quick_open_include_ignored: bool,
    quick_open_index: native_quick_open_ui::QuickOpenIndexSlot,
    quick_open_path: native_quick_open_ui::QuickOpenPathCheck,
    explorer_filter_input: Entity<QuickOpenInput>,
    file_index: Option<Arc<WorkspaceFileIndex>>,
    file_index_loading: bool,
    file_index_dirty: bool,
    file_index_request: u64,
    content_query: Option<Entity<QuickOpenInput>>,
    content_include_input: Entity<QuickOpenInput>,
    content_exclude_input: Entity<QuickOpenInput>,
    content_search_subscriptions: Vec<gpui::Subscription>,
    content_input_snapshot: (String, String, String),
    content_search_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    content_details_visible: bool,
    content_include_ignored: bool,
    workspace_replace: Option<native_workspace_replace_ui::NativeWorkspaceReplace>,
    workspace_replace_ticket: u64,
    content_search_scope: WorktreeContentScope,
    content_search_options: ContentSearchOptions,
    content_collapsed_files: std::collections::HashSet<ContentFileKey>,
    content_collapsed_dirs: std::collections::HashSet<ContentDirectoryKey>,
    content_view_as_tree: bool,
    content_worktrees_searched: usize,
    content_worktrees_skipped: usize,
    content_loading: bool,
    content_watch_pending: bool,
    open_file_refresh: native_editor_host_ui::OpenFileRefresh,
    content_matches: Arc<Vec<WorktreeContentMatch>>,
    content_results_scroll: UniformListScrollHandle,
    content_truncated: bool,
    content_error: Option<String>,
    content_searched_query: String,
    content_request: u64,
    /// Textual identifier occurrences, intentionally NOT LSP semantic references.
    references_symbol: Option<String>,
    references_matches: Arc<Vec<WorktreeContentMatch>>,
    references_results_scroll: gpui_kit::base::VirtualListScrollHandle,
    references_loading: bool,
    references_error: Option<String>,
    references_truncated: bool,
    references_request: u64,
    semantic_navigation: native_semantic_navigation_ui::SemanticNavigationUi,
    external_editor_ui: native_external_editor_ui::ExternalEditorUi,
    powershell_ui: native_powershell_ui::PowerShellUi,
    review_browser_url: Option<String>,
    review_browser_error: Option<String>,
    git_snapshot: Option<GitSnapshot>,
    git_repository: native_git_repository_ui::GitRepositorySelection,
    git_local_branches: Vec<String>,
    git_graph_selected_commit: Option<String>,
    git_graph_range_anchor: Option<native_git_graph_rows_ui::GraphRangeAnchor>,
    git_original_tabs: GitOriginalTabs,
    git_original_active: bool,
    git_original_request: u64,
    git_selected_changes: HashSet<alera_gpui_desktop::git_inspect::GitChangeRow>,
    git_selected_folders: HashSet<FolderKey>,
    git_keyboard_focus: gpui::FocusHandle,
    git_selection_anchor: Option<GitSidebarSelectionItem>,
    git_sidebar_options: GitSidebarOptions,
    git_sidebar_scroll: UniformListScrollHandle,
    git_sidebar_scroll_filter: String,
    /// Source Control keeps changed files here; clicking them opens a center diff.

    /// Keep infrequent Git/remote operations out of the primary Source Control workflow.
    git_history: Option<Arc<GitHistorySnapshot>>,
    /// Cached bounded topology and refs for the central Graph viewport.
    git_graph_render_cache: Option<native_git_graph_rows_ui::GitGraphViewCache>,
    git_center_graph_scroll: UniformListScrollHandle,
    git_graph_rail_navigation: native_git_graph_ui::DenseRailNavigation,
    git_sidebar_history: native_git_history_sidebar::SidebarGitHistory,
    git_sidebar_commit_inspector: native_git_graph_sidebar_ui::SidebarCommitInspector,
    git_center_graph_filter: String,
    git_history_open: bool,
    /// Center the checked-out commit once its row is loaded.
    git_graph_focus_pending: bool,
    git_graph_search_open: bool,
    /// Sidebar Graph visibility is independent of the mixed Git History tab.
    git_history_sidebar_open: bool,
    /// Temporary full-height Graph projection; mixed Terminal/Editor tabs stay untouched.
    /// Whether the real, workspace-local mixed-pane Git History tab exists.
    git_history_tab_open: bool,
    mcp_git_history_instance: alera_core::mcp_editor::NativeOpenInstance,
    /// Whether the Git History tab currently has foreground focus.
    git_graph_center_open: bool,
    git_history_options: GitHistoryOptions,
    git_favorites_busy: bool,
    git_favorites_scope: Option<String>,
    git_favorites_last_directory: Option<String>,
    git_favorites_request: u64,
    git_favorites_last_refresh: Instant,
    git_history_loading: bool,
    git_history_watch_pending: bool,
    git_history_error: Option<String>,
    git_history_request: u64,
    /// Cancels the previous background Graph scan when a newer view wins.
    git_history_cancel: Arc<AtomicBool>,
    git_merge_message_prefilled: bool,
    git_line_stats: alera_gpui_desktop::git_line_stats::GitLineStatsMap,
    git_line_stats_request: u64,
    git_action_progress: Option<&'static str>,
    git_open_resolver_pending: bool,
    /// Branch deletion that ran without force, and whether Git refused it.
    git_force_delete_pending: Option<(
        native_git_graph_operations_ui::BranchDeletionOrigin,
        String,
        bool,
    )>,
    git_context_item: Option<GitSidebarSelectionItem>,
    git_clicked_diff: Option<u64>,
    /// Scroll position of each pane's tab strip and the tab it last revealed.
    tab_strips: [(
        gpui::ScrollHandle,
        Option<(WorkbenchTabIdentity, usize, gpui::Pixels)>,
    ); 2],
    git_filter_input: Entity<QuickOpenInput>,
    git_graph_search_input: Entity<QuickOpenInput>,
    git_branch_picker_input: Entity<QuickOpenInput>,
    git_branch_picker_mode: Option<GitGraphBranchPickerMode>,
    git_branch_picker_ticket: u64,
    git_status_branch_picker_viewport:
        Option<std::rc::Rc<native_branch_picker_ui::BranchPickerViewport>>,
    git_commit_input: Entity<QuickOpenInput>,
    git_commit_draft_loading: bool,
    git_commit_draft_request: u64,
    git_ai_prompt_preview: Option<GitStagedCommitPrompt>,
    git_ai_prompt_loading: bool,
    git_ai_auto_generate_after_preview: bool,
    git_ai_prompt_request: u64,
    git_ai_generate_loading: bool,
    git_ai_generate_request: u64,
    git_ai_generate_cancel: Arc<AtomicBool>,
    git_branch_input: Entity<QuickOpenInput>,
    git_action_busy: bool,
    git_action_request: u64,
    git_action_status: String,
    /// Last Git status already offered as a toast.
    toasted_git_status: String,
    toasts: Entity<native_toast_ui::ToastHost>,
    /// Conflicts currently active, so a refresh does not repeat their toast.
    notified_shared_scratch_conflicts: HashSet<(PathBuf, String)>,
    /// Right-click menu of one row in the status bar branch list.
    status_branch_row_menu: Option<native_git_graph_center_ui::BranchRowMenu>,
    /// Context menus have no close callback in GPUI Kit; the shell clears this
    /// on outside click or Escape while the shared Native webview is hidden.
    native_context_menu_open: bool,
    native_popup_menu_open: bool,
    git_loading: bool,
    git_refresh_gate: GitRefreshGate,
    git_metadata_queue: GitMetadataQueue,
    git_metadata_error: Option<String>,
    git_watch_service: Option<GitWatchService>,
    git_watch_signal: Arc<workbench_idle_timers::IdleWakeSignal>,
    git_error: Option<String>,
    git_diff: Option<String>,
    git_branch_comparison: Option<Arc<BranchFileComparison>>,
    git_branch_comparison_root: Option<PathBuf>,
    git_branch_compare_loading: bool,
    /// Central Graph compares immutable branch tips; sidebar preserves merge-base mode.
    git_graph_compare_center: bool,
    /// Repository/directory scope captured when the central comparison began.
    git_graph_compare_scope: Option<String>,
    git_graph_compact_history_only: bool,
    git_graph_compare_all: bool,
    git_graph_compare_selected: Option<usize>,
    git_graph_compare_patch: Arc<native_git_graph_compare_ui::CenterBranchPatch>,
    git_graph_preview_cache: alera_gpui_desktop::git_committed_preview_cache::CommittedPreviewCache<
        native_git_graph_compare_ui::CachedGraphPreview,
    >,
    git_graph_preview_queue: alera_gpui_desktop::git_committed_preview_queue::CommittedPreviewQueue,
    git_comparison_discovery: DiscoveryQueue,
    // Independent Graph view preferences survive selected-file changes.
    git_graph_compare_full: bool,
    git_graph_compare_split: bool,
    git_graph_compare_hunk: Option<usize>,
    git_graph_compare_scroll: UniformListScrollHandle,
    git_graph_compare_files_scroll: UniformListScrollHandle,
    git_sidebar_compare_files_scroll: UniformListScrollHandle,
    git_ref_lookup: std::cell::RefCell<Option<GitRefLookup>>,
    git_diff_loading: bool,
    git_diff_request: u64,
    git_reading: native_branch_range_ui::reading_ui::Reading,
    git_reading_reopen: native_branch_range_ui::reading_ui::ReadingReopenCache,
    git_file_compare_ticket: u64,
    git_file_compare_result: Option<(
        u64,
        Result<alera_gpui_desktop::git_file_revision_compare::GitFileRevisionComparison, String>,
    )>,
    git_file_compare_split: bool,
    /// Independent of split/unified layout: full file or only changed hunks.
    git_file_compare_full: bool,
    git_file_compare_rows: Arc<Vec<alera_gpui_desktop::git_file_split_diff::GitSplitDiffRow>>,
    git_file_compare_full_rows: Arc<Vec<alera_gpui_desktop::git_file_split_diff::GitSplitDiffRow>>,
    git_file_compare_patch_rows:
        Option<Arc<Vec<alera_gpui_desktop::git_file_split_diff::GitUnifiedPatchRow>>>,
    git_file_compare_full_unified_rows:
        Arc<Vec<alera_gpui_desktop::git_file_split_diff::GitDiffCell>>,
    git_file_compare_full_error: Option<String>,
    git_file_compare_additions: usize,
    git_file_compare_deletions: usize,
    git_file_compare_clipped: bool,
    /// Opt-in, immutable mixed workbench comparison tabs. No editor buffers
    /// or Host PTY ownership is delegated to this view-only store.
    git_compare_tabs: GitFileCompareTabs,
    working_diffs: WorkingDiffTabs<native_working_diff_ui::WorkingDiffView>,
    markdown_previews: native_markdown_preview_ui::MarkdownPreviews,
    active_working_diff: Option<u64>,
    working_diff_request: u64,
    git_compare_find: HashMap<
        native_git_compare_viewport::CompareViewportOwner,
        native_git_compare_find_ui::CompareFindUi,
    >,
    git_compare_viewports: HashMap<
        native_git_compare_viewport::CompareViewportKey,
        native_git_compare_viewport::CompareViewport,
    >,
    git_compare_page_restore: HashMap<
        native_git_compare_viewport::CompareViewportOwner,
        native_git_file_compare_ui::ComparePageRestore,
    >,
    /// Explicitly selected view-only compare, independent of Editor/Host.
    active_git_compare_tab: Option<u64>,
    git_branch_range_tabs: Vec<native_branch_range_ui::NativeBranchRangeTab>,
    /// Editor instances shown as their pane's replaceable preview.
    preview_editors: std::collections::HashSet<u64>,
    active_branch_range_tab: Option<u64>,
    next_branch_range_id: u64,
    git_branch_range_draft: Option<native_branch_range_ui::BranchRangeDraft>,
    git_committed_file_picker:
        Option<std::rc::Rc<native_git_graph_compare_ui::CommittedFilePicker>>,
    /// Temporary three-way snapshot from unresolved stages or a planned merge.
    /// It never owns an EditorDocument or exposes Git mutation controls.
    center_git_conflict: Option<native_git_conflict_ui::CenterConflictPreview>,
    center_git_conflict_request: u64,
    center_git_conflict_scroll: [UniformListScrollHandle; 3],
    pinned_conflict_tabs: native_git_conflict_ui::PinnedConflictTabs,
    active_pinned_conflict: Option<u64>,
    workspace_generation: u64,
    editor_epoch: u64,
    mixed_tabs: WorkbenchTabs,
    /// The Host records are authoritative; this only remembers pane ordering.
    host_pin_snapshots: HashMap<(String, String), HostTabPinSnapshot>,
    host_pins_loading: bool,
    host_pins_busy: bool,
    host_pins_request: u64,
    host_pins_error: Option<String>,
    mixed_panes: WorkbenchPaneLayout,
    mixed_layout_restore: Option<SavedWorkbenchLayoutV1>,
    sidebar_tab_orders: native_sidebar_tab_order_ui::SidebarTabOrders,
    /// Guard deferred file-backed Editor hydration against early Host layout reconciliation.
    startup_editor_restore_pending: bool,
    /// The saved read-only preview is still being read off the UI thread.
    /// Persisting or switching before it lands must not replace that snapshot
    /// with the still-empty in-memory tab list.
    startup_preview_restore_pending: bool,
    mixed_layout_read_only: bool,
    mixed_tab_context: Option<WorkbenchTabIdentity>,
    detached_host_window: Option<native_detached_terminal_ui::DetachedHostWindow>,
    detached_host_ticket: u64,
    runtime_bridge: Option<RuntimeCliBridge>,
    scratch_tabs_refresh_loading: bool,
    scratch_tabs_refresh_request: u64,
    scratch_tabs_last_refresh: Instant,
    status_bar: Entity<native_status_bar::StatusBar>,
    mcp_ui_bridge: Option<NativeMcpUiBridge>,
    mcp_ui_window_id: String,
    mcp_ui_status: String,
    mcp_ui_ready: bool,
    mcp_pending_terminal_focus:
        Vec<alera_gpui_desktop::mcp_ui_bridge::PendingNativeMcpTerminalFocus>,
    mcp_host_workspaces: Vec<alera_gpui_desktop::terminal::RegisteredHostWorkspace>,
    mcp_host_workspaces_loading: bool,
    mcp_host_workspaces_request: u64,
    mcp_compare_busy: bool,
    mcp_compare_request: u64,
    mcp_workspace_create_busy: bool,
    mcp_workspace_create_request: u64,
    native_settings_store: Option<NativeSettingsStore>,
    native_settings: NativeSettings,
    terminal_engine_ui: native_terminal_engine_ui::TerminalEngineUi,
    native_settings_error: Option<String>,
    keep_alive_busy: bool,
    keep_alive_active: bool,
    keep_alive_status: String,
    runtime_quit: native_runtime_quit_ui::RuntimeQuitUi,
    diagnostics_ui: native_diagnostics_ui::DiagnosticsUi,
    native_updates_ui: native_updates_ui::NativeUpdatesUi,
    pull_request_ui: native_pull_request_ui::PullRequestUi,
    archive_sweep_ui: native_archive_sweep_ui::ArchiveSweepUi,
    account_mobile_ui: native_account_mobile_ui::AccountMobileUi,
    peer_access_ui: native_peer_access_ui::PeerAccessUi,
    remote_hosts_ui: native_remote_hosts_ui::RemoteHostsUi,
    quota_settings_ui: native_quota_settings_ui::QuotaSettingsUi,
    skill_install_ui: native_skill_install_ui::SkillInstallUi,
    privacy_support_ui: native_privacy_support_ui::PrivacySupportUi,
    execution_plans: alera_gpui_desktop::execution_plans::ExecutionPlansPanel,
    automations_ui: native_automations_ui::AutomationsUi,
    native_scrollback_busy: bool,
    native_scrollback_status: String,
    native_code_copy_busy: bool,
    native_code_copy_status: String,
    native_osc52_busy: bool,
    native_osc52_status: String,
    native_close_confirmation_busy: bool,
    native_close_confirmation_status: String,
    shell_environment_reload_busy: bool,
    shell_environment_reload_status: String,
    private_cloud_snapshot: Option<serde_json::Value>,
    private_cloud_busy: bool,
    private_cloud_status: String,
    private_cloud_request: u64,
    private_cloud_input: Entity<QuickOpenInput>,
    private_cloud_preferences: native_private_cloud_ui::PrivatePreferenceState,
    lead_settings: native_lead_settings_ui::LeadSettingsPanel,
    history_sync_snapshot: Option<HistorySyncSnapshot>,
    history_sync_loading: bool,
    history_sync_busy: bool,
    history_sync_request: u64,
    history_sync_status: String,
    history_sync_edit: Option<HistorySyncAccount>,
    history_sync_input: Entity<QuickOpenInput>,
    agy_accounts_snapshot: Option<AgyAccountsSnapshot>,
    agy_account_edit: Option<AgyAccountEdit>,
    agy_account_remove_confirm: Option<String>,
    agy_account_id_input: Entity<QuickOpenInput>,
    agy_account_name_input: Entity<QuickOpenInput>,
    settings_section: Option<String>,
    settings_modal_focus: gpui::FocusHandle,
    settings_catalog_scroll: ScrollHandle,
    settings_nav_scroll: ScrollHandle,
    settings_projects_scroll: ScrollHandle,
    settings_kit_dialog_open: bool,
    /// The preview language changes only visible text, never host settings.
    settings_menu_locale: UiLocale,
    settings_menu_language: String,
    /// Validated read-only model projection from Rust Host. No local JSON.
    settings_extra_values: serde_json::Map<String, serde_json::Value>,
    settings_shared_busy: bool,
    settings_native_profile_migrated: bool,
    settings_shared_request: u64,
    settings_shared_last_refresh: Instant,
    settings_shared_error: Option<String>,
    settings_menu_search: Entity<QuickOpenInput>,
    text_action_settings: native_text_action_settings_ui::TextActionSettingsUi,
    ai_assist_settings: native_ai_assist_settings_ui::AiAssistSettingsUi,
    /// Prevent Host locale/placeholder refreshes from resetting the content scroll.
    settings_menu_last_query: String,
    settings_shortcut_search: Entity<QuickOpenInput>,
    keyboard_settings: alera_gpui_desktop::shared_keyboard::SharedKeyboardSettings,
    keyboard_recording: Option<native_keyboard_settings_ui::ShortcutRecording>,
    keyboard_recording_error: Option<String>,
    /// Classic-style searchable theme pickers. Query is UI-only, not Host data.
    settings_exclusion_input: Entity<QuickOpenInput>,
    /// Editable Classic-compatible font draft. Only explicit Apply writes Host CAS.
    settings_font_family_input: Entity<QuickOpenInput>,
    /// Last authoritative Host font, used to preserve unsaved edits on refresh.
    settings_font_family_last_synced: String,
    /// Saved locale and explicit draft for shared AI Dictation preferences.
    settings_dictation_language_input: Entity<QuickOpenInput>,
    settings_dictation_language_base: Option<serde_json::Value>,
    settings_reset: native_settings_reset_ui::SettingsResetUi,
    workspace_directory_ui: native_workspace_directory_ui::WorkspaceDirectoryUi,
    remote_dictation: native_remote_dictation_ui::RemoteDictationUi,
    whisper_models: native_whisper_models_ui::WhisperModelsUi,
    /// Queried once from GPUI's platform text system on first Terminal Settings visit.
    settings_terminal_fonts: Option<Vec<String>>,
    last_auto_git_fetch: Instant,
    agent_profiles: Vec<AgentProfileRow>,
    /// Local CLI availability is separate from the Host Agent Profile catalog.
    installed_agent_clis: Vec<InstalledAgentCli>,
    installed_agent_clis_loading: bool,
    installed_agent_clis_request: u64,
    agent_profiles_loading: bool,
    agent_profiles_request: u64,
    agent_selected_profile: Option<String>,
    agent_profiles_ui: native_settings_agent_profiles_ui::AgentProfilesUi,
    agents_settings_ui: native_settings_agents_ui::AgentsSettingsUi,
    agent_prompt_input: Entity<QuickOpenInput>,
    agent_launch_busy: bool,
    agent_launch_request: u64,
    agent_pending_tab: Option<LaunchedAgentTab>,
    /// Keep + → Agent's original pane across prompt entry and Host launch
    /// confirmation; never attach to whichever tab happens to be focused.
    agent_launch_pane: Option<PaneAttachGuard>,
    agent_status: String,
    global_agent_history_open: bool,
    global_agent_history_consent: bool,
    global_agent_history_input: Entity<QuickOpenInput>,
    global_agent_history_account_input: Entity<QuickOpenInput>,
    global_agent_history_project_input: Entity<QuickOpenInput>,
    global_agent_history_workspace_input: Entity<QuickOpenInput>,
    global_agent_history_resume_profile_input: Entity<QuickOpenInput>,
    global_agent_history_resume_armed: Option<String>,
    /// Reuse unconfirmed Host mutation UUIDs on an explicit user retry.
    global_agent_history_pending_mutations: std::collections::HashMap<String, String>,
    global_agent_history_located: std::collections::HashMap<String, (String, String)>,
    global_agent_history_provider: Option<String>,
    global_agent_history_filters_expanded: bool,
    global_agent_history_resume_expanded: Option<String>,
    global_agent_history_clear_armed: bool,
    global_agent_history_busy: bool,
    global_agent_history_request: u64,
    global_agent_history_status: String,
    global_agent_history_results: Vec<native_global_agents_ui::GlobalHistoryPreview>,
    global_agent_history_results_revision: u64,
    global_agent_history_results_list: gpui::ListState,
    global_agent_history_resume_dialog_ticket: u64,
    /// Original provider-native dialogue remains separate from live PTY output.
    global_agent_transcript_target: Option<native_global_agents_ui::GlobalAgentPromptTarget>,
    global_agent_transcript_messages: Vec<native_global_agents_ui::OriginalConversationMessage>,
    global_agent_transcript_list: gpui::ListState,
    global_agent_transcript_message_origin: i64,
    global_agent_transcript_dialog_ticket: u64,
    global_agent_transcript_before: Option<u64>,
    global_agent_transcript_busy: bool,
    global_agent_transcript_request: u64,
    global_agent_transcript_status: String,
    global_agent_target: Option<native_global_agents_ui::GlobalAgentPromptTarget>,
    /// Separate Host-verified VT inspector; never changes active Workspace.
    global_agent_inspector: Option<native_global_agents_ui::GlobalAgentInspectorState>,
    global_agent_inspector_epoch: u64,
    global_agent_inspector_input: Entity<QuickOpenInput>,
    global_agent_inspector_focus: gpui::FocusHandle,
    global_agent_submit_busy: bool,
    global_agent_submit_status: String,
    global_agent_control_armed: Option<(native_global_agents_ui::GlobalAgentPromptTarget, bool)>,
    global_agent_control_busy: bool,
    global_agent_control_status: String,
    /// Host-confirmed pin feedback; a pending action is never shown as saved.
    global_agent_pin_feedback: Option<String>,
    global_agent_pin_pending: Option<(String, String, String)>,
    /// Hidden dashboard cards do not detach or terminate Host PTYs.
    global_agent_hidden: HashSet<(String, String, String)>,
    global_agent_show_hidden: bool,
    /// Present Global Agents as a near-full-window workspace overlay.
    global_agent_maximized: bool,
    /// Collapsed status sections only affect rendering; Host sessions remain live.
    global_agent_collapsed_groups: HashSet<u8>,
    global_agent_dashboard_lanes: std::cell::RefCell<native_global_agents_ui::DashboardLaneBoard>,
    /// Review-only view never writes to Host or hides waiting Agent PTYs.
    global_agent_needs_review_only: bool,
    /// At most one expanded live context timeline; avoids unbounded UI cache.
    global_agent_expanded_timeline: Option<native_global_agents_ui::GlobalAgentPromptTarget>,
    /// Secondary actions remain discoverable without making each Kanban card enormous.
    /// Shared by the sidebar and the Dashboard; keyed by exact Host identity
    /// and completion epoch, not by the most recent background update.
    agent_completion_acknowledgements: HashMap<(String, String, String), String>,
    /// Finished turns and their read state, shared by the Host.
    agent_activity: native_global_agents_ui::AgentActivityUi,
    global_agent_search_input: Entity<QuickOpenInput>,
    global_agent_create_filter_input: Entity<QuickOpenInput>,
    global_agent_create_project: Option<String>,
    global_agent_create_picker: Option<u8>,
    /// Dashboard-only explicit cross-project launch; no pane reattachment.
    global_agent_create_open: bool,
    global_agent_create_workspace: Option<String>,
    global_agent_create_agent: Option<String>,
    global_agent_create_profile: Option<String>,
    global_agent_create_prompt_input: Entity<QuickOpenInput>,
    global_agent_create_busy: bool,
    global_agent_create_request: u64,
    global_agent_create_pending: Option<native_global_agents_ui::GlobalAgentLaunchReceipt>,
    global_agent_create_expected_agent: Option<String>,
    global_agent_create_journal: Option<(PathBuf, PendingHostCreate)>,
    global_agent_create_inventory_verified: bool,
    global_agent_create_ack_armed: bool,
    global_agent_create_status: String,
    terminals: TerminalDock,
    terminal_panes: TerminalPaneLayout,
    terminal_input: Entity<QuickOpenInput>,
    terminal_tool: Option<native_terminal_tools_ui::NativeTerminalTool>,
    terminal_composer_tool: Option<native_terminal_tools_ui::NativeTerminalTool>,
    terminal_links: [native_terminal_links_ui::TerminalLinkPointer; 2],
    terminal_session_state: native_terminal_session_state_ui::TerminalSessionState,
    local_dictation: native_local_dictation_ui::LocalDictationUi,
    terminal_tool_ticket: u64,
    terminal_toolbar_moving: Option<native_terminal_toolbar_ui::ToolbarCorner>,
    terminal_model_menu: native_terminal_model_ui::TerminalModelMenuUiState,
    terminal_cursor_blink: native_terminal_grid_ui::CursorBlinkClock,
    composer_drafts: Vec<native_terminal_tools_ui::NativeComposerDraft>,
    secondary_terminal_input: Entity<QuickOpenInput>,
    terminal_keyboard_focus: gpui::FocusHandle,
    secondary_terminal_keyboard_focus: gpui::FocusHandle,
    terminal_key_queue: VecDeque<String>,
    terminal_key_queue_target: Option<TerminalTabContextTarget>,
    terminal_key_sending: bool,
    terminal_key_release_gate: TerminalKeyReleaseGate,
    terminal_focus_lease: Option<(PaneSlot, TerminalTabContextTarget, u64)>,
    terminal_auto_resize: TerminalAutoResizeGate,
    terminal_viewport_observations: native_terminal_grid_ui::ViewportObservations,
    terminal_resize_signal: Arc<workbench_idle_timers::IdleWakeSignal>,
    // Outstanding legacy main-window resize calls must finish before the
    // same Host handle can move to the independent observed viewport.
    main_terminal_resize_inflight: Vec<String>,
    terminal_line_selection: Option<TerminalLineSelection>,
    terminal_pointer_capture: Option<(PaneSlot, TerminalPointerCapture)>,
    terminal_drag_edge_pane: Option<PaneSlot>,
    terminal_drag_edge_clock: native_terminal_grid_ui::DragEdgeScrollClock,
    terminal_create_flow: TerminalCreateFlow,
    // One-shot intent for Workspace selection, not a keep-alive PTY policy.
    initial_terminal_pending: bool,
    terminal_create_journal: Option<PendingHostCreate>,
    terminal_create_inventory_verified: bool,
    terminal_create_pane: Option<PendingTerminalPane>,
    queued_terminal_creates: VecDeque<native_terminal_create_queue_ui::QueuedTerminalCreate>,
    unsaved_workspace_files: native_workspace_unsaved_files_ui::UnsavedWorkspaceFiles,
    terminal_layout_restore: Option<TerminalLayout>,
    terminal_restore_loading: bool,
    terminal_list_loading: bool,
    /// Prevent an async inventory started before a status push from
    /// resurrecting stale Agent Hook state after the push arrives.
    agent_presence_event_generation: u64,
    /// Host events and inventories share one delivery rule engine. No OS
    /// toast is emitted until explicit Native-only ownership is confirmed.
    agent_notification_delivery: AgentNotificationDelivery,
    agent_notification_clock: Instant,
    /// Separate Host-owned operational Hook settings; unlike the portable
    /// notification toggle, these live in runtimeSettings.agentStatusHooks.
    agent_hook_switches: Option<AgentHookSettingsSnapshot>,
    agent_hook_write_loading: bool,
    agent_hook_ui_status: String,
    agent_hook_switches_loading: bool,
    agent_hook_switches_request: u64,
    agent_hook_switches_last_refresh: Instant,
    #[cfg(windows)]
    agent_windows_toast: WindowsAgentToastPresenter,
    agent_navigation: AgentNavigationQueue,
    terminal_read_loading: Option<String>,
    terminal_split_read_loading: bool,
    terminal_poll: TerminalPollGate,
    terminal_poll_cadence: TerminalPollCadence,
    terminal_output_signal: Arc<alera_gpui_desktop::terminal_output_signal::TerminalOutputSignal>,
    terminal_stream: Option<NativeTerminalStreamBridge>,
    terminal_stream_retry: TerminalStreamRetryGate,
    terminal_drivers: alera_gpui_desktop::terminal_driver_presence::TerminalDriverPresence,
    terminal_stream_view_snapshot: Vec<(String, u64)>,
    terminal_tick: u64,
}

impl Workbench {
    /// A pending composition or ASCII duplicate marker belongs to the
    /// previous Host tab, not the next pane/Workspace selection.
    fn clear_terminal_text_inputs(&mut self, cx: &mut Context<Self>) {
        self.terminal_input.update(cx, |input, cx| input.clear(cx));
        self.secondary_terminal_input
            .update(cx, |input, cx| input.clear(cx));
    }

    /// Keep the old Host owner until provisional text and pending input finish.
    fn terminal_handoff_busy(&self, cx: &App) -> bool {
        self.terminal_input.read(cx).composing()
            || self.secondary_terminal_input.read(cx).composing()
            || self.terminal_key_sending
            || !self.terminal_key_queue.is_empty()
            || self.terminal_pointer_capture.is_some()
    }

    fn allow_terminal_handoff(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.terminal_handoff_busy(cx) {
            return true;
        }
        self.terminals.status = "Finish Terminal input before switching tabs or panes".into();
        cx.notify();
        false
    }

    /// Returns true when this was a multi-selection gesture, which must not
    /// also open or expand the clicked row. All views share visible ordering.
    fn select_explorer_row(
        &mut self,
        path: &Path,
        visible: &[PathBuf],
        ctrl: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .explorer_multi_selection
            .click(path, visible, ctrl, shift)
        {
            return false;
        }
        self.explorer_selection = Some(path.to_path_buf());
        window.focus(&self.explorer_keyboard_focus, cx);
        if ctrl || shift {
            self.explorer_context_menu = None;
            self.model.set_status(format!(
                "Selected {} Explorer item(s)",
                self.explorer_multi_selection.len()
            ));
            cx.notify();
            return true;
        }
        false
    }

    /// A user-selected primary Editor/Explorer tab replaces the transient
    /// center Git projection. The read-only Original tab and dirty documents
    /// retain ownership of their data; secondary tabs keep the primary view.
    fn release_primary_center_overlays(&mut self, pane: PaneSlot) {
        self.uncover_workspace();
        if pane == PaneSlot::Primary {
            self.git_original_active = false;
            self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
            self.center_git_conflict = None;
        }
    }

    fn prepare_explorer_file_open(&mut self, path: &Path) {
        self.explorer_context_menu = None;
        self.explorer_selection = Some(path.to_path_buf());
    }

    fn click_explorer_file(
        &mut self,
        path: &Path,
        permanent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_explorer_file_open(path);
        // A Markdown file has its own preview, so it never goes to an
        // external editor on its own.
        if self.open_markdown_file(path, false, window, cx) {
            self.cancel_implicit_code_open();
            return;
        }
        if self.request_explorer_code_open(path, permanent, window, cx) {
            return;
        }
        self.click_explorer_file_internal(path, window, cx);
    }

    /// The explicit Open in Alera action and preview promotion must never
    /// honor the implicit external-editor preference.
    fn open_explorer_file_in_alera(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_implicit_code_open();
        self.prepare_explorer_file_open(path);
        self.click_explorer_file_internal(path, window, cx);
    }

    fn is_open_beside_modifier(modifiers: &gpui::Modifiers) -> bool {
        is_open_beside_chord(
            modifiers.control,
            modifiers.platform,
            modifiers.alt,
            modifiers.shift,
            cfg!(target_os = "macos"),
        )
    }

    fn open_explorer_file_beside(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_implicit_code_open();
        self.prepare_explorer_file_open(path);
        if self.open_markdown_file(path, true, window, cx) {
            return;
        }
        if self.open_file_beside(path, window, cx) {
            self.persist_session();
        }
        cx.notify();
    }

    fn click_explorer_file_internal(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_markdown_file(path, false, window, cx) {
            return;
        }
        // Classic's ordinary file activation is editable. Keep existing dirty
        // buffers and pane ownership; never create a read-only duplicate.
        if self.focus_detached_editor_path(path, None, cx).is_some() {
            self.explorer_preview_active = false;
            return;
        }
        if let Some((pane, instance)) = self.editor_instance_for_path(path, cx) {
            if !self.focus_editor_instance(pane, instance, cx) {
                return;
            }
            self.preview_editors.remove(&instance);
            self.release_primary_center_overlays(pane);
            self.explorer_preview_active = false;
            if let Some(editor) = self.focused_editor() {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
            }
            cx.notify();
            return;
        }
        if self.model.open_path(path) {
            self.explorer_preview_active = false;
            self.open_editor(cx);
            if let Some(editor) = self.focused_editor() {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
            }
            self.persist_session();
        } else if let Some(reason) = self.model.external_open_reason(path) {
            #[cfg(windows)]
            if self.try_open_native_document_preview(path, window, cx) {
                return;
            }
            self.offer_default_application(path.to_path_buf(), reason, window, cx);
        }
        cx.notify();
    }

    /// The unsupported-file action captures an exact workspace file; no
    /// automatic external process launch and no unsupported editor tab.
    fn offer_default_application(
        &mut self,
        path: PathBuf,
        reason: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        let locale = self.settings_menu_locale;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let path = path.clone();
            dialog
                .title(tr(locale, "Open with Default Application"))
                .width(px(440.))
                .confirm()
                .ok_text(tr(locale, "Open with Default Application"))
                .description(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr_message(locale, &reason)),
                        ),
                )
                .on_ok(move |_, _, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        if view.workspace_generation == generation {
                            view.open_default_workspace_file(&path, cx);
                        }
                    });
                    true
                })
        });
    }

    fn open_default_workspace_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let root = alera_gpui_desktop::dropped_files::document_root(self.model.root(), path);
        let Some(relative) = path.strip_prefix(&root).ok().map(Path::to_path_buf) else {
            self.model
                .set_status("Select an existing file to open externally");
            cx.notify();
            return;
        };
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    alera_gpui_desktop::git_external_open::launch_default_application_file(
                        &root, &relative,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation == generation {
                    view.model.set_status(match result {
                        Ok(()) => "Opened file with system default application".into(),
                        Err(error) => format!("Default application refused: {error}"),
                    });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn refresh_project_tree(&mut self, cx: &mut Context<Self>) {
        let saved = self.saved_projects.clone();
        let recent = self.recent_workspaces.clone();
        let active = self.model.root().to_path_buf();
        let bridge = self.runtime_bridge.clone();
        let generation = self.workspace_generation;
        self.project_tree_request = self.project_tree_request.wrapping_add(1);
        let request = self.project_tree_request;
        self.project_tree_loading = true;
        cx.spawn(async move |view, cx| {
            let (mut groups, runtime_result, order_result) = cx
                .background_spawn(async move {
                    let mut snapshot = WorktreeReadSnapshot::default();
                    let runtime_result = bridge
                        .as_ref()
                        .map(|bridge| bridge.list_runtime_catalog_with_snapshot(&mut snapshot));
                    let order_result = bridge
                        .as_ref()
                        .map(|bridge| bridge.sidebar_order_snapshot());
                    let registered = runtime_result
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .map(|catalog| {
                            catalog
                                .projects
                                .iter()
                                .map(|project| project.root.clone())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let groups = collect_project_tree_with_snapshot(
                        &saved,
                        &recent,
                        &registered,
                        &active,
                        &mut snapshot,
                    );
                    (groups, runtime_result, order_result)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.project_tree_request != request {
                    return;
                }
                match runtime_result {
                    Some(Ok(mut catalog)) => {
                        view.keep_leaving_workspaces(&mut catalog);
                        view.runtime_catalog = Some(Arc::new(catalog));
                        view.runtime_catalog_error = None;
                    }
                    Some(Err(error)) => {
                        view.runtime_catalog = None;
                        view.runtime_catalog_error = Some(error.to_string());
                    }
                    None => {
                        view.runtime_catalog = None;
                        view.runtime_catalog_error = Some("Classic Alera CLI unavailable".into());
                    }
                }
                if let Some(Ok(prefs)) = order_result {
                    view.accept_sidebar_order_prefs(prefs);
                }
                view.keep_leaving_worktrees(&mut groups);
                order_project_groups(
                    &mut groups,
                    view.runtime_catalog.as_deref(),
                    view.sidebar_order_prefs.as_ref(),
                );
                view.project_tree_groups = groups;
                view.project_tree_loading = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn update_explorer_visibility(
        &mut self,
        next: ExplorerVisibilityOptions,
        cx: &mut Context<Self>,
    ) {
        let previous = self.explorer_visibility;
        if previous == next {
            return;
        }
        // Explorer preferences are shared with Classic. Never optimistically
        // mutate the tree or write Native JSON before Host CAS acknowledges.
        if previous.show_hidden != next.show_hidden && previous.show_ignored != next.show_ignored {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Change one Explorer visibility option at a time",
            ));
            cx.notify();
            return;
        }
        let (path, value) = if previous.show_hidden != next.show_hidden {
            ("explorer.showHiddenFiles", next.show_hidden)
        } else {
            ("explorer.showIgnoredFiles", next.show_ignored)
        };
        self.change_shared_desktop_setting(path, serde_json::json!(value), cx);
    }

    fn run_explorer_menu_action(
        &mut self,
        action: ExplorerMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.explorer_context_menu.take() {
            self.explorer_selection = menu.path;
        }
        match action {
            ExplorerMenuAction::File(action) => self.begin_explorer_action(action, window, cx),
            ExplorerMenuAction::Clipboard(mode) => self.set_explorer_clipboard(mode, cx),
            ExplorerMenuAction::Paste => self.paste_explorer_clipboard(cx),
            ExplorerMenuAction::OpenInAlera => {
                if let Some(path) = self.explorer_selection.clone() {
                    self.open_explorer_file_in_alera(&path, window, cx);
                }
            }
            ExplorerMenuAction::OpenInOtherPane => {
                if let Some(path) = self.explorer_selection.clone() {
                    self.open_explorer_file_beside(&path, window, cx);
                }
            }
            ExplorerMenuAction::OpenDefaultApplication => {
                if let Some(path) = self.explorer_selection.clone() {
                    self.open_default_workspace_file(&path, cx);
                }
            }
            ExplorerMenuAction::RevealInFileManager => {
                let result = self
                    .explorer_selection
                    .as_ref()
                    .ok_or_else(|| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            tr(self.settings_menu_locale, "Select a file or folder first"),
                        )
                    })
                    .and_then(|path| {
                        ExplorerFiles::new(self.model.root())?.reveal_in_file_manager(path)
                    });
                match result {
                    Ok(()) => self.model.set_quiet_status(tr(
                        self.settings_menu_locale,
                        "Opened system file manager",
                    )),
                    Err(error) => self.model.set_error_status(
                        tr(
                            self.settings_menu_locale,
                            "Cannot reveal selected item: {error}",
                        )
                        .replace("{error}", &error.to_string()),
                    ),
                }
                cx.notify();
            }
            ExplorerMenuAction::ViewCurrentGitDiff => {
                if let Some(path) = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.is_file())
                {
                    if let Ok(relative) = path.strip_prefix(self.git_root()) {
                        let relative = relative.to_path_buf();
                        self.right_sidebar_view = RightSidebarView::Git;
                        self.save_sidebar_layout(cx);
                        self.open_working_diff(
                            alera_gpui_desktop::git_working_diff_tabs::WorkingDiffTarget::File {
                                relative,
                                area: None,
                            },
                            false,
                            false,
                            cx,
                        );
                    }
                }
            }
            ExplorerMenuAction::CopyAbsolutePath | ExplorerMenuAction::CopyRelativePath => {
                let Some(path) = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.starts_with(self.model.root()) && path.exists())
                else {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Choose an existing Explorer item first",
                    ));
                    cx.notify();
                    return;
                };
                let text = if action == ExplorerMenuAction::CopyRelativePath {
                    path.strip_prefix(self.model.root())
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/")
                } else {
                    path.to_string_lossy().into_owned()
                };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                self.model.set_quiet_status(tr(
                    self.settings_menu_locale,
                    if action == ExplorerMenuAction::CopyRelativePath {
                        "Copied path relative to the project root"
                    } else {
                        "Copied full file/folder path"
                    },
                ));
                cx.notify();
            }
            ExplorerMenuAction::CollapseFolder => {
                if let Some(folder) = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.is_dir())
                {
                    if let Some(tree) = &mut self.tree {
                        if let Ok(relative) = folder.strip_prefix(self.model.root()) {
                            if let Err(error) = tree.collapse(relative) {
                                self.model.set_error_status(
                                    tr(
                                        self.settings_menu_locale,
                                        "Collapse folder refused: {error}",
                                    )
                                    .replace("{error}", &error.to_string()),
                                );
                            }
                        }
                    }
                }
                cx.notify();
            }
            ExplorerMenuAction::Refresh => {
                self.model.refresh_directory();
                if let Some(tree) = &mut self.tree {
                    if let Err(error) = tree.refresh() {
                        self.model.set_error_status(
                            tr(
                                self.settings_menu_locale,
                                "Explorer refresh failed: {error}",
                            )
                            .replace("{error}", &error.to_string()),
                        );
                    }
                }
                self.refresh_git(cx);
                self.file_index = None;
                self.quick_open_index.invalidate();
                if !self
                    .explorer_filter_input
                    .read(cx)
                    .query()
                    .trim()
                    .is_empty()
                {
                    self.ensure_file_index(cx);
                }
                cx.notify();
            }
            ExplorerMenuAction::GitHistory => self.open_explorer_selection_history(cx),
            ExplorerMenuAction::CompareLatestRevision | ExplorerMenuAction::CompareWithBranch => {
                let relative = self
                    .explorer_selection
                    .as_ref()
                    .filter(|path| path.is_file())
                    .and_then(|path| path.strip_prefix(self.model.root()).ok())
                    .map(Path::to_path_buf);
                if let Some(relative) = relative {
                    if action == ExplorerMenuAction::CompareLatestRevision {
                        self.open_git_file_revision_comparison(relative, None, window, cx);
                    } else {
                        self.open_git_file_branch_picker(relative, window, cx);
                    }
                }
            }
        }
    }

    /// Each pane owns a separate native viewport and its own EditorTabs.
    /// Dirty buffers are moved between owners, never cloned or reopened.
    fn editor_for_pane(&self, pane: PaneSlot) -> Option<Entity<NativeEditor>> {
        match pane {
            PaneSlot::Primary => self.editor.clone(),
            PaneSlot::Secondary => self.secondary_editor.clone(),
        }
    }

    fn editor_for_instance(
        &self,
        instance: u64,
        cx: &App,
    ) -> Option<(PaneSlot, Entity<NativeEditor>)> {
        for slot in [PaneSlot::Primary, PaneSlot::Secondary] {
            if let Some(editor) = self.editor_for_pane(slot) {
                if editor.read(cx).contains_tab_instance(instance) {
                    return Some((slot, editor));
                }
            }
        }
        None
    }

    fn focused_editor(&self) -> Option<Entity<NativeEditor>> {
        self.editor_for_pane(self.mixed_panes.focused_pane())
            .or_else(|| self.editor.clone())
            .or_else(|| self.secondary_editor.clone())
    }

    /// The pane and opaque tab instance already editing `path`, if any.
    /// Canonical-path comparison lets preview/promotion reuse the live
    /// buffer instead of opening a second tab for the same file.
    fn editor_instance_for_path(&self, path: &Path, cx: &Context<Self>) -> Option<(PaneSlot, u64)> {
        let canonical = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        [PaneSlot::Primary, PaneSlot::Secondary]
            .into_iter()
            .find_map(|pane| {
                let owner = self.editor_for_pane(pane)?;
                owner
                    .read(cx)
                    .file_backed_tab_instances()
                    .into_iter()
                    .find(|(_, open)| open == &canonical)
                    .map(|(instance, _)| (pane, instance))
            })
    }

    /// Focus the exact live editor tab `instance` in `pane` and make it the
    /// workbench's active mixed tab.
    fn focus_editor_instance(
        &mut self,
        pane: PaneSlot,
        instance: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(owner) = self.editor_for_pane(pane) else {
            return false;
        };
        if !owner.update(cx, |editor, cx| editor.activate_tab_instance(instance, cx)) {
            self.model
                .set_status("Finish editor composition before switching files");
            cx.notify();
            return false;
        }
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.mixed_panes.activate(&WorkbenchTabIdentity::Editor {
            editor_epoch: self.editor_epoch,
            instance,
        });
        self.center_view = CenterView::Editor;
        self.uncover_workspace();
        true
    }

    /// Reuse a live main-window buffer before touching the preview model.
    /// A blocked activation (for example IME composition) must never fall
    /// through to a second buffer or be reported as a successful open.
    fn focus_existing_main_editor_path(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let (pane, instance) = self.editor_instance_for_path(path, cx)?;
        if !self.focus_editor_instance(pane, instance, cx) {
            return Some(false);
        }
        self.preview_editors.remove(&instance);
        self.release_primary_center_overlays(pane);
        self.git_graph_center_open = false;
        self.explorer_preview_active = false;
        if self.model.release_path(path) {
            self.sync_mixed_tabs(cx);
            self.save_mixed_pane_layout(cx);
        }
        self.model
            .set_status("Focused existing editor buffer; no duplicate opened");
        cx.notify();
        Some(true)
    }

    /// Git and MCP open a real working file, not a read-only preview of a
    /// buffer that is already alive. Keep the old preview validation for new
    /// documents, but do not make live-buffer reuse depend on its capacity.
    /// Detached editors are routed by the caller (with a location for MCP).
    fn open_main_working_editor_path(
        &mut self,
        candidate: &Path,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let path = dunce::canonicalize(candidate).map_err(|_| "file_missing")?;
        if !path.starts_with(self.model.root()) || !path.is_file() {
            return Err("file_missing");
        }
        if let Some(focused) = self.focus_existing_main_editor_path(&path, cx) {
            return if focused { Ok(()) } else { Err("not_visible") };
        }
        if !self.model.open_path(&path) {
            return Err("file_missing");
        }
        self.open_editor(cx);
        let visible = self.center_view == CenterView::Editor
            && self.focused_editor().is_some_and(|owner| {
                let editor = owner.read(cx);
                !editor.tabs_empty() && editor.document().path() == Some(path.as_path())
            });
        if visible {
            Ok(())
        } else {
            Err("not_visible")
        }
    }

    fn move_non_editor_tab_beside(
        &mut self,
        id: &WorkbenchTabIdentity,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(id, WorkbenchTabIdentity::Editor { .. }) {
            return false;
        }
        let source = if self.mixed_panes.tabs_in(PaneSlot::Primary).contains(id) {
            PaneSlot::Primary
        } else if self.mixed_panes.tabs_in(PaneSlot::Secondary).contains(id) {
            PaneSlot::Secondary
        } else {
            return false;
        };
        match plan_open_beside(&self.mixed_panes, Some(source)) {
            OpenBesidePlan::Focus { .. } => {
                self.mixed_panes.activate(id);
                cx.notify();
                true
            }
            OpenBesidePlan::BlockedKeepOneInPrimary => {
                self.model.set_info_status(tr(
                    self.settings_menu_locale,
                    if self.mixed_panes.has_secondary() {
                        "Keep at least one tab in the first pane"
                    } else {
                        "Open another tab before moving this file to a second pane"
                    },
                ));
                cx.notify();
                false
            }
            OpenBesidePlan::MoveAndFocus {
                destination,
                split_right,
            } => {
                if split_right && !self.can_open_in_new_secondary_pane() {
                    self.model.set_error_status(tr(
                        self.settings_menu_locale,
                        "Cannot open another pane while restoring layout",
                    ));
                    cx.notify();
                    return false;
                }
                if !self.split_input_handoff_ready(cx) {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Finish active input before opening in another pane",
                    ));
                    cx.notify();
                    return false;
                }
                if !self.mixed_panes.move_to(id, destination) {
                    return false;
                }
                if split_right && self.mixed_panes.has_secondary() {
                    self.mixed_panes.set_direction(PaneDirection::Right);
                }
                self.mixed_panes.activate(id);
                self.save_mixed_pane_layout(cx);
                self.refresh_terminal_split_output(cx);
                cx.notify();
                true
            }
            OpenBesidePlan::OpenIn { .. } => false,
        }
    }

    fn can_open_in_new_secondary_pane(&self) -> bool {
        self.detached_host_window.is_none()
            && self.mixed_layout_restore.is_none()
            && !self.startup_preview_restore_pending
            && !self.editor_transfer_in_progress
    }

    /// Open `candidate` in the opposite workbench pane (creating a horizontal
    /// right split when needed) without duplicating a live mutable buffer or
    /// emptying Primary. Matches Classic's open-in-other-pane semantics.
    fn open_file_beside(
        &mut self,
        candidate: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Ok(path) = dunce::canonicalize(candidate) else {
            self.model
                .set_status("Cannot open this file; refresh the workspace index");
            cx.notify();
            return false;
        };
        if !path.starts_with(self.model.root()) || !path.is_file() {
            self.model
                .set_status("Cannot open this file; refresh the workspace index");
            cx.notify();
            return false;
        }
        if let Some(opened) = self.focus_detached_editor_path(&path, None, cx) {
            self.explorer_preview_active = false;
            return opened;
        }
        let existing = self.editor_instance_for_path(&path, cx);
        if let Some((_, instance)) = existing {
            self.preview_editors.remove(&instance);
        }
        let plan = plan_open_beside(&self.mixed_panes, existing.map(|(pane, _)| pane));
        match plan {
            OpenBesidePlan::Focus { pane } => {
                let Some((_, instance)) = existing else {
                    return false;
                };
                if !self.focus_editor_instance(pane, instance, cx) {
                    return false;
                }
                self.release_primary_center_overlays(pane);
                self.git_graph_center_open = false;
                self.explorer_preview_active = false;
                if let Some(editor) = self.editor_for_pane(pane) {
                    window.focus(&editor.read(cx).focus_handle(cx), cx);
                }
                self.sync_mixed_tabs(cx);
                cx.notify();
                true
            }
            OpenBesidePlan::BlockedKeepOneInPrimary => {
                if let Some((pane, instance)) = existing {
                    let _ = self.focus_editor_instance(pane, instance, cx);
                    self.release_primary_center_overlays(pane);
                    self.git_graph_center_open = false;
                    self.explorer_preview_active = false;
                    if let Some(editor) = self.editor_for_pane(pane) {
                        window.focus(&editor.read(cx).focus_handle(cx), cx);
                    }
                }
                self.model.set_info_status(tr(
                    self.settings_menu_locale,
                    if self.mixed_panes.has_secondary() {
                        "Keep at least one tab in the first pane"
                    } else {
                        "Open another tab before moving this file to a second pane"
                    },
                ));
                cx.notify();
                false
            }
            OpenBesidePlan::MoveAndFocus {
                destination,
                split_right,
            } => {
                let Some((_, instance)) = existing else {
                    return false;
                };
                if split_right && !self.can_open_in_new_secondary_pane() {
                    self.model.set_error_status(tr(
                        self.settings_menu_locale,
                        "Cannot open another pane while restoring layout",
                    ));
                    cx.notify();
                    return false;
                }
                if !self.split_input_handoff_ready(cx) {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Finish active input before opening in another pane",
                    ));
                    cx.notify();
                    return false;
                }
                let id = WorkbenchTabIdentity::Editor {
                    editor_epoch: self.editor_epoch,
                    instance,
                };
                if !self.transfer_editor_to_pane(&id, destination, cx) {
                    return false;
                }
                if split_right && self.mixed_panes.has_secondary() {
                    self.mixed_panes.set_direction(PaneDirection::Right);
                }
                if !self.focus_editor_instance(destination, instance, cx) {
                    return false;
                }
                self.release_primary_center_overlays(destination);
                self.git_graph_center_open = false;
                self.explorer_preview_active = false;
                if let Some(editor) = self.editor_for_pane(destination) {
                    window.focus(&editor.read(cx).focus_handle(cx), cx);
                }
                self.save_mixed_pane_layout(cx);
                self.refresh_terminal_split_output(cx);
                cx.notify();
                true
            }
            OpenBesidePlan::OpenIn {
                destination,
                split_right,
            } => {
                if split_right && !self.can_open_in_new_secondary_pane() {
                    self.model.set_error_status(tr(
                        self.settings_menu_locale,
                        "Cannot open another pane while restoring layout",
                    ));
                    cx.notify();
                    return false;
                }
                if destination == PaneSlot::Secondary && !self.split_input_handoff_ready(cx) {
                    self.model.set_info_status(tr(
                        self.settings_menu_locale,
                        "Finish active input before opening in another pane",
                    ));
                    cx.notify();
                    return false;
                }
                let root = self.model.root().to_path_buf();
                let opened_status = if let Some(owner) = self.editor_for_pane(destination) {
                    owner
                        .update(cx, |editor, cx| editor.open_in_place(&root, &path, cx))
                        .map(|effect| effect.status().to_owned())
                } else {
                    let mut tabs = EditorTabs::new(self.draft_store());
                    match tabs.open_file_at_start(&root, &path) {
                        Ok(effect) => {
                            let status = effect.status().to_owned();
                            match destination {
                                PaneSlot::Primary => self.install_editor(tabs, cx),
                                PaneSlot::Secondary => self.install_secondary_editor(tabs, cx),
                            }
                            Ok(status)
                        }
                        Err(error) => Err(error),
                    }
                };
                match opened_status {
                    Ok(status) => {
                        self.model.set_status(status);
                        self.model.release_path(&path);
                        self.active_git_compare_tab = None;
                        self.active_branch_range_tab = None;
                        self.active_working_diff = None;
                        self.markdown_previews.active = None;
                        self.git_original_active = false;
                        self.git_graph_center_open = false;
                        self.explorer_preview_active = false;
                        self.center_view = CenterView::Editor;
                        self.release_primary_center_overlays(destination);
                        self.sync_mixed_tabs(cx);
                        if split_right && self.mixed_panes.has_secondary() {
                            self.mixed_panes.set_direction(PaneDirection::Right);
                        }
                        if let Some((pane, instance)) = self.editor_instance_for_path(&path, cx) {
                            let _ = self.focus_editor_instance(pane, instance, cx);
                            if let Some(editor) = self.editor_for_pane(pane) {
                                window.focus(&editor.read(cx).focus_handle(cx), cx);
                            }
                        }
                        self.save_mixed_pane_layout(cx);
                        cx.notify();
                        true
                    }
                    Err(error) => {
                        self.model.set_status(format!(
                            "Cannot edit {}: {error}. Recovery draft kept for investigation when one exists.",
                            path.display()
                        ));
                        cx.notify();
                        false
                    }
                }
            }
        }
    }

    fn all_editor_files_and_active(
        &self,
        cx: &Context<Self>,
    ) -> (Vec<(u64, PathBuf)>, Option<u64>) {
        let mut files = Vec::new();
        for editor in self.all_editor_owners() {
            files.extend(editor.read(cx).file_backed_tab_instances());
        }
        let active = self
            .focused_editor()
            .and_then(|editor| editor.read(cx).active_tab_instance());
        (files, active)
    }

    fn observe_native_editor(&mut self, editor: &Entity<NativeEditor>, cx: &mut Context<Self>) {
        let workspace_generation = self.workspace_generation;
        cx.subscribe(
            editor,
            move |workbench, _, saved: &editor_ui::EditorFileSaved, cx| {
                if workbench.workspace_generation != workspace_generation {
                    return;
                }
                workbench
                    .native_web_preview
                    .borrow()
                    .reload_for_saved_path(&saved.path);
            },
        )
        .detach();
        cx.subscribe(
            editor,
            move |workbench, _, request: &editor_ui::EditorFileRequest, cx| {
                if workbench.workspace_generation != workspace_generation {
                    return;
                }
                // The editor is still being updated; run after its lease ends.
                let request = *request;
                let owner = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = request.window.update(cx, |_, window, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            view.run_editor_file_request(request, window, cx)
                        });
                    });
                });
            },
        )
        .detach();
        cx.observe(editor, move |workbench, _, cx| {
            if workbench.workspace_generation != workspace_generation
                || workbench.editor_transfer_in_progress
            {
                return;
            }
            if workbench
                .editor
                .as_ref()
                .is_some_and(|entity| entity.read(cx).tabs_empty())
            {
                workbench.editor = None;
            }
            if workbench
                .secondary_editor
                .as_ref()
                .is_some_and(|entity| entity.read(cx).tabs_empty())
            {
                workbench.secondary_editor = None;
            }
            workbench.sync_markdown_previews(false, cx);
            let (files, active) = workbench.all_editor_files_and_active(cx);
            let files_changed = files != workbench.editor_file_layout_snapshot;
            let changed = files_changed || active != workbench.editor_active_layout_snapshot;
            workbench.editor_file_layout_snapshot = files;
            workbench.editor_active_layout_snapshot = active;
            if changed && workbench.mixed_layout_restore.is_none() {
                if files_changed {
                    // A live editor buffer is canonical for its path; drop
                    // any read-only preview chip that would duplicate it.
                    for (_, path) in &workbench.editor_file_layout_snapshot {
                        workbench.model.release_path(path);
                    }
                }
                workbench.sync_mixed_tabs(cx);
                workbench.save_mixed_pane_layout(cx);
            }
            cx.notify();
        })
        .detach();
    }

    fn install_editor(&mut self, tabs: EditorTabs, cx: &mut Context<Self>) {
        if self.editor.is_none()
            && self.secondary_editor.is_none()
            && self.detached_editor_window.is_none()
        {
            self.editor_epoch = self.editor_epoch.wrapping_add(1);
        }
        let syntax_theme = self
            .settings_extra_values
            .get("editor.themeName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Alera")
            .to_owned();
        let editor = cx.new(|cx| NativeEditor::new(tabs, cx));
        self.configure_editor_owner(&editor, cx);
        let locale = self.settings_menu_locale;
        editor.update(cx, |editor, cx| {
            editor.set_local_tab_strip_visible(false, cx);
            editor.set_tab_size(self.native_settings.editor_tab_size, cx);
            editor.set_syntax_theme(&syntax_theme, cx);
            editor.set_locale(locale, cx);
        });
        self.editor = Some(editor.clone());
        (
            self.editor_file_layout_snapshot,
            self.editor_active_layout_snapshot,
        ) = self.all_editor_files_and_active(cx);
        self.observe_native_editor(&editor, cx);
    }

    fn install_secondary_editor(&mut self, tabs: EditorTabs, cx: &mut Context<Self>) {
        // The first Editor might be created directly in an existing Host-only
        // second pane. It still needs a fresh generation-bound document ID.
        if self.editor.is_none()
            && self.secondary_editor.is_none()
            && self.detached_editor_window.is_none()
        {
            self.editor_epoch = self.editor_epoch.wrapping_add(1);
        }
        let syntax_theme = self
            .settings_extra_values
            .get("editor.themeName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Alera")
            .to_owned();
        let editor = cx.new(|cx| NativeEditor::new(tabs, cx));
        self.configure_editor_owner(&editor, cx);
        let locale = self.settings_menu_locale;
        editor.update(cx, |editor, cx| {
            editor.set_local_tab_strip_visible(false, cx);
            editor.set_tab_size(self.native_settings.editor_tab_size, cx);
            editor.set_syntax_theme(&syntax_theme, cx);
            editor.set_locale(locale, cx);
        });
        self.secondary_editor = Some(editor.clone());
        (
            self.editor_file_layout_snapshot,
            self.editor_active_layout_snapshot,
        ) = self.all_editor_files_and_active(cx);
        self.observe_native_editor(&editor, cx);
    }

    /// Collapse never leaves a selected-but-invisible file available for
    /// accidental batch Stage/Unstage/Discard.
    fn clear_git_change_selection(&mut self) {
        self.git_selected_changes.clear();
        self.git_selected_folders.clear();
        self.git_selection_anchor = None;
    }

    fn toggle_git_sidebar_section(&mut self, section: SectionKey, cx: &mut Context<Self>) {
        if !self.git_sidebar_options.collapsed_sections.insert(section) {
            self.git_sidebar_options.collapsed_sections.remove(&section);
        }
        self.clear_git_change_selection();
        cx.notify();
    }

    fn toggle_git_sidebar_folder(&mut self, folder: FolderKey, cx: &mut Context<Self>) {
        if !self
            .git_sidebar_options
            .collapsed_folders
            .insert(folder.clone())
        {
            self.git_sidebar_options.collapsed_folders.remove(&folder);
        }
        self.clear_git_change_selection();
        cx.notify();
    }

    fn git_sidebar_all_groups_collapsed(&self) -> bool {
        let (sections, folders) = self.git_collapsible_groups();
        let options = &self.git_sidebar_options;
        !sections.is_empty()
            && sections
                .iter()
                .all(|key| options.collapsed_sections.contains(key))
            && (options.view == GitSidebarViewMode::Flat
                || folders
                    .iter()
                    .all(|key| options.collapsed_folders.contains(key)))
    }

    fn toggle_git_sidebar_collapse_all(&mut self, cx: &mut Context<Self>) {
        if self.git_sidebar_all_groups_collapsed() {
            self.git_sidebar_options.collapsed_sections.clear();
            self.git_sidebar_options.collapsed_folders.clear();
        } else {
            let (sections, folders) = self.git_collapsible_groups();
            self.git_sidebar_options.collapsed_sections.extend(sections);
            self.git_sidebar_options.collapsed_folders.extend(folders);
        }
        cx.notify();
    }

    fn toggle_git_sidebar_view(&mut self, cx: &mut Context<Self>) {
        self.git_sidebar_options.view = match self.git_sidebar_options.view {
            GitSidebarViewMode::Flat => GitSidebarViewMode::Tree,
            GitSidebarViewMode::Tree => GitSidebarViewMode::Flat,
        };
        self.clear_git_change_selection();
        self.git_sidebar_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    fn toggle_git_sidebar_group(&mut self, cx: &mut Context<Self>) {
        self.git_sidebar_options.grouping = match self.git_sidebar_options.grouping {
            GitSidebarGroupMode::ByArea => GitSidebarGroupMode::Unified,
            GitSidebarGroupMode::Unified => GitSidebarGroupMode::ByArea,
        };
        self.clear_git_change_selection();
        self.git_sidebar_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    fn git_sidebar_item_selected(&self, item: &GitSidebarSelectionItem) -> bool {
        match item {
            GitSidebarSelectionItem::File(row) => self.git_selected_changes.contains(row),
            GitSidebarSelectionItem::Folder(key) => self.git_selected_folders.contains(key),
        }
    }

    fn select_git_sidebar_item(
        &mut self,
        row: GitSidebarSelectionItem,
        visible: &[GitSidebarSelectionItem],
        toggle: bool,
        shift: bool,
    ) {
        if !visible.contains(&row) {
            return;
        }
        if shift {
            if let Some(anchor) = self.git_selection_anchor.as_ref() {
                if let (Some(from), Some(to)) = (
                    visible.iter().position(|entry| entry == anchor),
                    visible.iter().position(|entry| entry == &row),
                ) {
                    if !toggle {
                        self.git_selected_changes.clear();
                        self.git_selected_folders.clear();
                    }
                    for entry in &visible[from.min(to)..=from.max(to)] {
                        if self.git_selected_changes.len() + self.git_selected_folders.len()
                            >= MAX_CHANGES
                        {
                            break;
                        }
                        match entry {
                            GitSidebarSelectionItem::File(file) => {
                                self.git_selected_changes.insert(file.clone());
                            }
                            GitSidebarSelectionItem::Folder(folder) => {
                                self.git_selected_folders.insert(folder.clone());
                            }
                        }
                    }
                    return;
                }
            }
        }
        if !toggle {
            self.git_selected_changes.clear();
            self.git_selected_folders.clear();
        }
        let was_selected = self.git_sidebar_item_selected(&row);
        if toggle && was_selected {
            match &row {
                GitSidebarSelectionItem::File(file) => {
                    self.git_selected_changes.remove(file);
                }
                GitSidebarSelectionItem::Folder(folder) => {
                    self.git_selected_folders.remove(folder);
                }
            }
        } else if self.git_selected_changes.len() + self.git_selected_folders.len() < MAX_CHANGES {
            match &row {
                GitSidebarSelectionItem::File(file) => {
                    self.git_selected_changes.insert(file.clone());
                }
                GitSidebarSelectionItem::Folder(folder) => {
                    self.git_selected_folders.insert(folder.clone());
                }
            }
        }
        self.git_selection_anchor = Some(row);
    }

    fn focus_git_context_row(
        &mut self,
        item: GitSidebarSelectionItem,
        visible: &[GitSidebarSelectionItem],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !visible.contains(&item) {
            return;
        }
        // Match Classic: right-clicking a selected row preserves the batch.
        // Right-clicking an unselected row selects that item only.
        if self.git_sidebar_item_selected(&item) {
            self.git_selection_anchor = Some(item);
        } else {
            self.select_git_sidebar_item(item, visible, false, false);
        }
        window.focus(&self.git_keyboard_focus, cx);
        cx.notify();
    }

    /// Git status rows reference worktree files, not immutable staged blobs.
    /// Recompute visibility and revalidate paths before sharing Explorer's
    /// non-overwriting, workspace-bound Copy/Cut clipboard.
    fn set_git_file_clipboard(
        &mut self,
        clicked: Option<GitSidebarSelectionItem>,
        mode: ExplorerClipboardMode,
        cx: &mut Context<Self>,
    ) {
        let mut options = self.git_sidebar_options.clone();
        options.filter = self.git_filter_input.read(cx).query().to_owned();
        let visible = self
            .git_snapshot
            .as_ref()
            .map(|snapshot| {
                layout_git_sidebar(&snapshot.visible_rows(""), &options).visible_items()
            })
            .unwrap_or_default();
        let row = clicked.filter(|item| visible.contains(item)).or_else(|| {
            preferred_visible_selection(
                self.git_selection_anchor.as_ref(),
                &self.git_selected_changes,
                &self.git_selected_folders,
                &visible,
            )
            .cloned()
        });
        let Some(row) = row else {
            self.model
                .set_status("Select a visible Git file or folder first");
            cx.notify();
            return;
        };
        let paths = selected_worktree_paths(
            self.git_root(),
            &row,
            &self.git_selected_changes,
            &self.git_selected_folders,
            &visible,
        );
        self.put_files_on_clipboard(&paths, mode, cx);
    }

    fn paste_git_at_selection(&mut self, cx: &mut Context<Self>) {
        let mut options = self.git_sidebar_options.clone();
        options.filter = self.git_filter_input.read(cx).query().to_owned();
        let visible = self
            .git_snapshot
            .as_ref()
            .map(|snapshot| {
                layout_git_sidebar(&snapshot.visible_rows(""), &options).visible_items()
            })
            .unwrap_or_default();
        let hovered = preferred_visible_selection(
            self.git_selection_anchor.as_ref(),
            &self.git_selected_changes,
            &self.git_selected_folders,
            &visible,
        )
        .map(|row| match row {
            GitSidebarSelectionItem::Folder((_, path)) => self.git_root().join(path),
            GitSidebarSelectionItem::File(file) => self
                .git_root()
                .join(&file.relative)
                .parent()
                .unwrap_or(self.git_root())
                .to_path_buf(),
        });
        self.paste_files_at(hovered, cx);
    }

    fn run_git_change_menu_action(
        &mut self,
        row: alera_gpui_desktop::git_inspect::GitChangeRow,
        action: GitChangeMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Recompute the current visible set at click time. A menu opened
        // before collapsing a folder or changing the filter cannot operate
        // on a now-hidden or stale row, even when it remains in selection.
        let mut options = self.git_sidebar_options.clone();
        options.filter = self.git_filter_input.read(cx).query().to_owned();
        let visible = self
            .git_snapshot
            .as_ref()
            .map(|snapshot| {
                layout_git_sidebar(&snapshot.visible_rows(""), &options).visible_files()
            })
            .unwrap_or_default();
        let valid = visible.contains(&row);
        if !valid {
            self.git_action_status = "Git change list changed; refresh before continuing".into();
            cx.notify();
            return;
        }
        match action {
            GitChangeMenuAction::History => {
                self.open_git_change_file_history(&self.git_workspace_path(&row.relative), cx);
            }
            GitChangeMenuAction::CompareLatestRevision => {
                self.open_git_file_revision_comparison(
                    self.git_workspace_path(&row.relative),
                    None,
                    window,
                    cx,
                );
            }
            GitChangeMenuAction::CompareWithBranch => {
                self.open_git_file_branch_picker(
                    self.git_workspace_path(&row.relative),
                    window,
                    cx,
                );
            }
            GitChangeMenuAction::AddToGitIgnore => {
                self.add_git_path_to_gitignore(row.relative, false, cx)
            }
            GitChangeMenuAction::OpenDefault => {
                let path = self.git_root().join(&row.relative);
                self.open_default_workspace_file(&path, cx);
            }
            GitChangeMenuAction::Original
                if matches!(row.area, GitChangeArea::Staged | GitChangeArea::Changes) =>
            {
                self.open_git_original_tab(row.relative, row.area, cx);
            }
            GitChangeMenuAction::OpenWorkingFile => {
                let path = self.git_root().join(&row.relative);
                let result = if let Some(focused) = self.focus_detached_editor_path(&path, None, cx)
                {
                    if focused {
                        Ok(())
                    } else {
                        Err("not_visible")
                    }
                } else {
                    self.open_main_working_editor_path(&path, cx)
                };
                if result.is_ok() {
                    self.model
                        .set_status(format!("Opened worktree file {}", row.relative.display()));
                } else if result == Err("file_missing") {
                    self.model.set_status("Worktree file is missing or cannot be opened; no Git original was modified");
                }
                cx.notify();
            }
            GitChangeMenuAction::OpenWorkingFileBeside => {
                let path = self.git_root().join(&row.relative);
                if self.open_file_beside(&path, window, cx) {
                    self.persist_session();
                }
                cx.notify();
            }
            GitChangeMenuAction::OpenExternal => {
                let root = self.model.root().to_path_buf();
                let relative = self.git_workspace_path(&row.relative);
                let generation = self.workspace_generation;
                // Classic's external-editor selection wins when the Host
                // supports it. Older Hosts retain the existing environment
                // override / OS-default path instead of inventing a choice.
                let selected_editor = self
                    .settings_extra_values
                    .get("editor.externalEditor")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                if let Some(editor) = selected_editor.as_ref() {
                    self.open_local_external_files(vec![relative], editor.clone(), false, cx);
                    return;
                }
                cx.spawn(async move |view, cx| {
                    let result = cx
                        .background_spawn(async move {
                            match selected_editor.as_deref() {
                                Some(editor) => alera_gpui_desktop::git_external_open::launch_mcp_external_editor(
                                    &root, &relative, editor, None, None,
                                ),
                                None => alera_gpui_desktop::git_external_open::launch_external_file(
                                    &root, &relative,
                                ),
                            }
                        })
                        .await;
                    view.update(cx, |view, cx| {
                        if view.workspace_generation != generation {
                            return;
                        }
                        view.model.set_status(match result {
                            Ok(()) => {
                                "Opened worktree file with configured external editor or default application"
                                    .into()
                            }
                            Err(error) => format!("External application refused: {error}"),
                        });
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            GitChangeMenuAction::CopyPath => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                    self.git_workspace_path(&row.relative)
                        .to_string_lossy()
                        .into_owned(),
                ));
            }
            GitChangeMenuAction::CopyFiles => {
                self.set_git_file_clipboard(
                    Some(GitSidebarSelectionItem::File(row)),
                    ExplorerClipboardMode::Copy,
                    cx,
                );
            }
            GitChangeMenuAction::CutFiles => {
                self.set_git_file_clipboard(
                    Some(GitSidebarSelectionItem::File(row)),
                    ExplorerClipboardMode::Cut,
                    cx,
                );
            }
            GitChangeMenuAction::PasteFiles => {
                let path = self.git_root().join(&row.relative);
                // Deleted Git entries have no working file; their parent may
                // still be a valid destination for a paste.
                let folder = path.parent().unwrap_or(self.git_root()).to_path_buf();
                self.paste_files_at(Some(folder), cx);
            }
            GitChangeMenuAction::RevealFile => {
                let generation = self.workspace_generation;
                self.reveal_git_item_in_explorer(
                    self.git_workspace_path(&row.relative),
                    false,
                    generation,
                    window,
                    cx,
                );
            }
            GitChangeMenuAction::Stage
            | GitChangeMenuAction::Unstage
            | GitChangeMenuAction::Discard => {
                self.run_git_row_action(&row, action, window, cx);
            }
            _ => {
                self.git_action_status = "Action is not supported for this Git status".into();
                cx.notify();
            }
        }
    }

    fn start_git_watch(&mut self, cx: &mut Context<Self>) {
        // Drop the old watcher first: events from a different workspace must
        // never invalidate the new workspace's Git snapshot.
        self.git_watch_service = None;
        let wake = self.git_watch_signal.clone();
        match GitWatchService::start_with_wake(self.model.root(), self.git_root(), move || {
            wake.raise();
        }) {
            Ok(service) => self.git_watch_service = Some(service),
            Err(error) => {
                self.git_action_status = format!("{error}; manual Refresh remains available");
                cx.notify();
            }
        }
        self.git_watch_signal.raise();
    }

    fn pump_git_watch(&mut self, cx: &mut Context<Self>) {
        self.pump_semantic_freshness(cx);
        let changes = self
            .git_watch_service
            .as_mut()
            .map(|watch| watch.poll(Instant::now()))
            .unwrap_or_default();
        if changes.files {
            self.explorer_watch_pending = true;
            self.file_index_dirty = true;
            self.quick_open_index.mark_dirty();
        }
        if changes.contents {
            self.content_watch_pending = true;
            self.open_file_refresh.pending = true;
        }
        if changes.contents || changes.files {
            self.sync_markdown_previews(true, cx);
        }
        self.refresh_open_files(cx);
        if self.explorer_watch_pending && !self.explorer_watch_loading {
            self.refresh_watched_explorer(cx);
        }
        if self.file_index_dirty
            && !self
                .explorer_filter_input
                .read(cx)
                .query()
                .trim()
                .is_empty()
        {
            self.ensure_file_index(cx);
        }
        if self.quick_open.is_some() && (self.file_index_dirty || self.quick_open_index.is_dirty())
        {
            self.ensure_quick_open_index(cx);
        }
        if self.content_watch_pending
            && self.right_sidebar_visible
            && self.right_sidebar_view == RightSidebarView::Search
            && self.content_search_scope == WorktreeContentScope::Current
            && self.workspace_replace.is_none()
            && !self.content_loading
            && !self.content_search_inputs_composing(cx)
            && self
                .content_query
                .as_ref()
                .is_some_and(|input| !input.read(cx).query().trim().is_empty())
        {
            self.search_project_contents_inner(true, cx);
        }
        if changes.status {
            self.refresh_git(cx);
        }
        if changes.graph {
            self.git_refs_changed(cx);
        }
    }

    /// Reconcile visible rows and the flat listing off the UI thread.
    /// Keep the active model, tabs, and scroll position while I/O runs.
    fn refresh_watched_explorer(&mut self, cx: &mut Context<Self>) {
        self.explorer_watch_pending = false;
        self.explorer_watch_loading = true;
        let tree = self.tree.as_ref().map(WorkspaceTree::prepare_refresh);
        let listing = self.model.prepare_listing_refresh();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let (tree, listing) = cx
                .background_spawn(
                    async move { (tree.map(|request| request.load()), listing.load()) },
                )
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.explorer_watch_loading = false;
                if let (Some(current), Some(Ok(fresh))) = (&mut view.tree, tree) {
                    if !current.apply_refresh(fresh) {
                        view.explorer_watch_pending = true;
                    }
                }
                if let Ok(fresh) = listing {
                    if !view.model.apply_listing_refresh(fresh) {
                        view.explorer_watch_pending = true;
                    }
                }
                // The next pump consumes one trailing dirty bit, not one
                // background task for every watcher notification.
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh_git(&mut self, cx: &mut Context<Self>) {
        // A mutation always requests a fresh read when it completes. Do not
        // publish reads captured while its index/HEAD may be changing.
        if self.git_action_busy {
            return;
        }
        self.git_metadata_queue.invalidate();
        self.git_metadata_error = None;
        if !self.git_refresh_gate.request() {
            return;
        }
        self.spawn_git_refresh(cx);
    }

    fn spawn_git_refresh(&mut self, cx: &mut Context<Self>) {
        let root = self.git_root().to_path_buf();
        let generation = self.workspace_generation;
        let action_ticket = self.git_action_request;
        self.git_loading = true;
        self.git_error = None;
        cx.spawn(async move |view, cx| {
            let requested = root.clone();
            let result = cx
                .background_spawn(async move {
                    let read = GitSnapshot::load_status(&root)?;
                    // A repository that vanished must not turn into the one around it.
                    if read.snapshot.repository_root != root {
                        return Err("The selected Git repository is no longer available".to_owned());
                    }
                    Ok((read, root))
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_root() != requested {
                    return;
                }
                let trailing = view.git_refresh_gate.complete();
                // Never let a read preceding a mutation republish its old
                // index. Repeated filesystem hints need one trailing scan.
                if view.git_action_request == action_ticket && !view.git_action_busy {
                    match result {
                        Ok((_, root)) if view.git_root() != root => {}
                        Ok((mut read, _)) => {
                            view.keep_workspace_changes(&mut read.snapshot);
                            let merge_in_progress = read.snapshot.merge_in_progress;
                            let merge_message = read.snapshot.merge_message.clone();
                            view.accept_git_snapshot(read.snapshot, cx);
                            view.git_error = None;
                            if merge_in_progress {
                                if !view.git_merge_message_prefilled {
                                    if let Some(msg) = merge_message.as_deref() {
                                        if view.git_commit_input.read(cx).query().trim().is_empty()
                                        {
                                            view.git_commit_input.update(cx, |input, cx| {
                                                input.set_query(msg, cx);
                                            });
                                        }
                                        view.git_merge_message_prefilled = true;
                                    }
                                }
                            } else {
                                view.git_merge_message_prefilled = false;
                            }
                            if !trailing {
                                view.git_metadata_queue.enqueue(read.identity);
                            }
                        }
                        Err(error) if !trailing => {
                            view.git_snapshot = None;
                            view.git_local_branches.clear();
                            view.git_error = Some(error);
                        }
                        Err(_) => {}
                    }
                }
                if trailing && !view.git_action_busy {
                    view.spawn_git_refresh(cx);
                } else {
                    if trailing {
                        view.git_refresh_gate.reset();
                    }
                    view.git_loading = false;
                    view.spawn_git_metadata(cx);
                    view.spawn_git_line_stats(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Keep what the status read does not know until the metadata read answers,
    /// and drop selected rows that are gone.
    fn accept_git_snapshot(&mut self, mut snapshot: GitSnapshot, cx: &mut Context<Self>) {
        if let Some(previous) = self
            .git_snapshot
            .as_ref()
            .filter(|previous| previous.branch == snapshot.branch)
        {
            snapshot.upstream = previous.upstream.clone();
            snapshot.upstream_configured = previous.upstream_configured;
            snapshot.has_stashes = previous.has_stashes;
        }
        let rows = snapshot
            .visible_rows("")
            .into_iter()
            .collect::<HashSet<_>>();
        self.git_selected_changes.retain(|row| rows.contains(row));
        self.git_snapshot = Some(snapshot);
        self.refresh_submodule_rows(cx);
        self.refresh_visible_working_diffs(cx);
    }

    /// A workspace in a subfolder shows and changes only its own files.
    fn keep_workspace_changes(&self, snapshot: &mut GitSnapshot) {
        if self.model.root().starts_with(&snapshot.repository_root)
            && self.model.root() != snapshot.repository_root
        {
            let workspace = self.model.root();
            let repository = snapshot.repository_root.clone();
            snapshot
                .changed_files
                .retain(|change| repository.join(&change.relative).starts_with(workspace));
        }
    }

    /// Repository scope for the history of one workspace file.
    fn git_history_scope_for(&self, relative: &Path) -> Option<String> {
        let scope = self.git_scope()?;
        relative.starts_with(&scope).then_some(scope)
    }

    fn spawn_git_line_stats(&mut self, cx: &mut Context<Self>) {
        if self.git_snapshot.is_none() || self.git_action_busy {
            return;
        }
        self.git_line_stats_request = self.git_line_stats_request.wrapping_add(1);
        let request = self.git_line_stats_request;
        let generation = self.workspace_generation;
        let root = self.git_root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    alera_gpui_desktop::git_line_stats::load_line_stats(&root)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_line_stats_request != request
                {
                    return;
                }
                view.git_line_stats = result.unwrap_or_default();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn spawn_git_metadata(&mut self, cx: &mut Context<Self>) {
        if self.git_action_busy || self.git_loading {
            return;
        }
        let Some(request) = self.git_metadata_queue.next() else {
            return;
        };
        let root = self.git_root().to_path_buf();
        let generation = self.workspace_generation;
        let action_ticket = self.git_action_request;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { GitMetadataRead::load(&root) })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                let mut accepted = false;
                if view.git_metadata_queue.is_current(&request)
                    && view.git_action_request == action_ticket
                    && !view.git_action_busy
                {
                    if let Some(snapshot) = view.git_snapshot.as_mut() {
                        match result
                            .and_then(|metadata| metadata.apply_to(&request.identity, snapshot))
                        {
                            Ok(branches) => {
                                view.git_local_branches = branches;
                                view.git_metadata_error = None;
                                accepted = true;
                            }
                            Err(error) => {
                                view.git_local_branches.clear();
                                view.git_metadata_error = Some(error);
                            }
                        }
                    }
                }
                view.git_metadata_queue.complete(&request, accepted);
                view.spawn_git_metadata(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh_git_history(&mut self, cx: &mut Context<Self>) {
        self.load_git_history(None, cx);
    }

    /// Installing the selected graph is the success boundary for MCP:
    /// a queued background read is NOT a visible Git Graph.
    fn load_git_history(
        &mut self,
        mcp_command: Option<NativeMcpUiCommand>,
        cx: &mut Context<Self>,
    ) {
        self.load_git_history_with_page_anchor(mcp_command, None, cx);
    }

    /// Only explicit page expansion is allowed to migrate an existing
    /// range anchor. Ordinary refresh and perspective changes invalidate it.
    fn load_git_history_with_page_anchor(
        &mut self,
        mcp_command: Option<NativeMcpUiCommand>,
        page_anchor: Option<native_git_graph_rows_ui::GraphRangeAnchor>,
        cx: &mut Context<Self>,
    ) {
        self.git_history_options.selected_repository = self.git_scope();
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        if self.git_history_options.active_scoped_favorites().is_none() {
            self.git_history_options.scoped_favorites = None;
        }
        if !self.git_history_options.supports_shared_favorites() {
            self.git_history_options.favorites_only = false;
        }
        // Immutable patches may remain across a refresh of the same repository,
        // but a scope change must retire the previous graph and pending workers.
        if self.git_graph_compare_center
            && self.git_graph_compare_scope != self.git_history_options.git_diff_root
        {
            self.close_center_branch_compare(cx);
            self.git_graph_selected_commit = None;
        }
        let options = self.git_history_options.clone();
        if self
            .git_graph_render_cache
            .as_ref()
            .is_some_and(|cache| !cache.retains_perspective(generation, &options))
        {
            self.git_graph_render_cache = None;
            self.git_graph_rail_navigation = Default::default();
            self.git_center_graph_scroll
                .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        }
        let filter = self.git_graph_search_input.read(cx).query().to_owned();
        let previous_graph = self
            .git_graph_render_cache
            .as_ref()
            .and_then(|cache| cache.expansion_source(generation, &options));
        let previous_history = previous_graph
            .as_ref()
            .and(self.git_history.as_ref())
            .cloned();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.git_history_cancel.store(true, Ordering::Release);
        self.git_history_cancel = Arc::clone(&cancelled);
        self.git_history_request = self.git_history_request.wrapping_add(1);
        let request = self.git_history_request;
        self.git_graph_range_anchor = page_anchor
            .filter(|anchor| {
                anchor.generation == generation
                    && anchor.perspective.same_history_perspective(&options)
                    && self.git_history_tab_open
                    && anchor.filter == self.git_graph_search_input.read(cx).query()
            })
            .map(|mut anchor| {
                anchor.request = request;
                anchor
            });
        self.git_history_loading = true;
        self.git_history_error = None;
        if self.git_history_options.git_diff_root != self.git_favorites_last_directory {
            self.refresh_shared_git_favorites(cx);
        }
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let is_cancelled = || cancelled.load(Ordering::Acquire);
                    let history = GitHistorySnapshot::load_filtered_reusing_cancellable(
                        &root,
                        &options,
                        previous_history.as_deref(),
                        &is_cancelled,
                    )?;
                    let cache = native_git_graph_rows_ui::GitGraphViewCache::prepare_reusing(
                        &history,
                        &options,
                        generation,
                        request,
                        &filter,
                        previous_graph.as_deref(),
                        &is_cancelled,
                    )
                    .ok_or_else(|| "Git Graph preparation cancelled".to_owned())?;
                    Ok::<_, String>((history, cache))
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_history_request != request {
                    if let Some(command) = mcp_command {
                        if let Some(bridge) = view.mcp_ui_bridge.as_mut() {
                            let _ = bridge.complete(
                                &command.request_id,
                                false,
                                None,
                                Some("not_visible"),
                            );
                        }
                    }
                    return;
                }
                view.git_history_loading = false;
                let refresh_after = std::mem::take(&mut view.git_history_watch_pending);
                let mut applied = false;
                match result {
                    Ok((history, mut cache)) => {
                        // A replaced page may lose the old commit if refs moved
                        // or the scan limit was reached. Never compare a stale
                        // anchor. Also honor cancel/filter changes during load.
                        if view.git_graph_range_anchor.is_some()
                            && (view.current_graph_range_anchor(cx).is_none()
                                || !view.git_graph_range_anchor.as_ref().is_some_and(|anchor| {
                                    history.commits.iter().any(|row| row.oid == anchor.oid)
                                }))
                        {
                            view.git_graph_range_anchor = None;
                        }
                        if view
                            .git_history_options
                            .active_scoped_favorites()
                            .is_some_and(|scope| {
                                history.repository_relative_root.as_ref()
                                    != Some(&scope.relative_root)
                            })
                        {
                            view.git_history_options.scoped_favorites = None;
                        }
                        let same_repository = history.repository_relative_root.is_some()
                            && view.git_history.as_ref().is_some_and(|previous| {
                                previous.repository_relative_root
                                    == history.repository_relative_root
                            });
                        if same_repository {
                            let filter = view.git_graph_search_input.read(cx).query().to_owned();
                            view.restore_git_graph_reading_position(&mut cache, &history, &filter);
                        }
                        view.git_history = Some(Arc::new(history));
                        view.git_graph_render_cache = Some(cache);
                        view.git_history_error = None;
                        applied = view.git_history_open
                            && (mcp_command.is_none()
                                || (view.git_history_tab_open
                                    && view.mcp_git_history_instance.current().is_some()
                                    && view
                                        .mixed_panes
                                        .active_in(view.mixed_panes.focused_pane())
                                        == Some(&WorkbenchTabIdentity::GitHistory)));
                    }
                    Err(error) => {
                        view.git_graph_range_anchor = None;
                        view.git_history = None;
                        view.git_ref_lookup.get_mut().take();
                        view.git_graph_render_cache = None;
                        view.git_history_error = Some(error);
                    }
                }
                if let Some(command) = mcp_command {
                    if let Some(bridge) = view.mcp_ui_bridge.as_mut() {
                        let _ = bridge.complete(
                            &command.request_id,
                            applied,
                            None,
                            if applied {
                                None
                            } else {
                                Some("ui_operation_failed")
                            },
                        );
                    }
                    view.mcp_ui_status = if applied {
                        "MCP: Native Git Graph loaded with requested filters".into()
                    } else {
                        "MCP: Native Git Graph failed or is not visible".into()
                    };
                }
                if refresh_after && view.git_history_open {
                    view.refresh_git_history(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn load_more_git_history(&mut self, cx: &mut Context<Self>) {
        if self.git_history_loading
            || !self.git_history_open
            || !self
                .git_history
                .as_ref()
                .is_some_and(|history| history.truncated && !history.scan_limit_reached)
        {
            return;
        }
        let current = self.git_history_options.max_commits.max(HISTORY_PAGE_STEP);
        let Some(next) = alera_gpui_desktop::git_history::next_history_limit(current) else {
            self.git_action_status = "Maximum bounded Git Graph history reached".into();
            cx.notify();
            return;
        };
        let anchor = self.current_graph_range_anchor(cx).cloned();
        self.git_history_options.max_commits = next;
        self.load_git_history_with_page_anchor(None, anchor, cx);
    }

    fn search_all_git_history(&mut self, cx: &mut Context<Self>) {
        let input = self.git_graph_search_input.read(cx);
        if input.composing() {
            self.git_action_status = "Finish IME composition before searching Git history".into();
            cx.notify();
            return;
        }
        let query = input.query().trim().to_owned();
        if query.len() > 512 || !GitGraphSearch::parse(&query).can_search_commits() {
            self.git_action_status =
                "Enter commit, author:, sha: or message: terms for full-history search".into();
            cx.notify();
            return;
        }
        self.git_history_options.search_query = Some(query);
        self.git_history_options.max_commits = 0;
        self.refresh_git_history(cx);
    }

    fn exit_git_history_search(&mut self, cx: &mut Context<Self>) {
        if self.git_history_options.search_query.take().is_some() {
            self.git_history_options.max_commits = 0;
            self.refresh_git_history(cx);
        }
    }

    /// Human-facing counterpart to MCP open_git_graph.filePath/gitDiffRoot:
    /// view the selected Explorer file or folder history in the same bounded
    /// read-only Native Git Graph, without modifying the Git repository.
    fn open_explorer_selection_history(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = self.explorer_selection.clone() else {
            self.model
                .set_status("Select an Explorer file or folder for Git history");
            cx.notify();
            return;
        };
        let scoped = (|| -> Result<(Option<String>, Option<String>), String> {
            let root = dunce::canonicalize(self.model.root()).map_err(|error| error.to_string())?;
            let selected = dunce::canonicalize(selected)
                .map_err(|_| "Selected Explorer item no longer exists".to_string())?;
            let relative = selected
                .strip_prefix(&root)
                .map_err(|_| "Selected Explorer item is outside this Workspace".to_string())?;
            if relative.as_os_str().is_empty() {
                return Ok((None, None));
            }
            let path = relative
                .to_str()
                .ok_or("Git history cannot use a non-Unicode Explorer path")?
                .replace('\\', "/");
            if selected.is_file() {
                Ok((Some(path), self.git_history_scope_for(relative)))
            } else if selected.is_dir() {
                Ok((None, Some(path)))
            } else {
                Err("Select a regular file or directory for Git history".into())
            }
        })();
        let (file_path, git_diff_root) = match scoped {
            Ok(scope) => scope,
            Err(error) => {
                self.model
                    .set_status(format!("Git history unavailable: {error}"));
                cx.notify();
                return;
            }
        };
        self.open_scoped_git_history(file_path, git_diff_root, cx);
    }

    /// A right-side Git row is still a valid History target when its worktree
    /// file has been deleted. Only normal relative pathspecs are accepted.
    fn open_git_change_file_history(&mut self, relative: &Path, cx: &mut Context<Self>) {
        let path = match git_history_file_filter(relative) {
            Ok(path) => path,
            Err(error) => {
                self.git_action_status = format!("Git file history refused: {error}");
                cx.notify();
                return;
            }
        };
        let scope = self.git_history_scope_for(relative);
        self.open_scoped_git_history(Some(path), scope, cx);
    }

    /// Show one file or folder in the Git Graph tab. Opening the graph
    /// normally removes the filter again.
    fn open_scoped_git_history(
        &mut self,
        file_path: Option<String>,
        git_diff_root: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let options = &mut self.git_history_options;
        options.file_path = file_path;
        options.git_diff_root = git_diff_root;
        options.selected_ref = None;
        options.favorites_only = false;
        options.all_branches = false;
        options.search_query = None;
        options.max_commits = 0;
        self.git_graph_focus_pending = false;
        self.activate_center_git_graph_tab(cx);
        self.refresh_git_history(cx);
    }

    /// A branch checked out in another linked worktree must be opened there
    /// rather than checked out in this worktree. Recheck Git HEAD on click to
    /// reject stale context-menu targets before switching the workspace.
    fn open_graph_branch_worktree(&mut self, branch: &str, cx: &mut Context<Self>) -> bool {
        let Some(target) =
            matching_branch_worktree(&self.worktrees, branch).map(|entry| entry.path.clone())
        else {
            // A locked/prunable worktree still owns this branch. Do not
            // silently try a second checkout when navigation is unavailable.
            if self
                .worktrees
                .iter()
                .any(|entry| entry.branch.as_deref() == Some(branch))
            {
                self.model.set_status(
                    "Branch is checked out in an unavailable worktree; refresh worktrees",
                );
                cx.notify();
                return true;
            }
            return false;
        };
        let actual = git2::Repository::discover(&target).ok().and_then(|repo| {
            repo.head().ok().and_then(|head| {
                if head.is_branch() {
                    head.shorthand().ok().map(str::to_owned)
                } else {
                    None
                }
            })
        });
        if actual.as_deref() != Some(branch) {
            self.model
                .set_status("Branch worktree changed; refresh worktrees before opening");
            self.refresh_worktrees(cx);
            cx.notify();
            return true;
        }
        self.switch_workspace(target, cx);
        true
    }

    fn compare_git_branch_files(
        &mut self,
        selected: String,
        direction: CompareDirection,
        cx: &mut Context<Self>,
    ) {
        self.start_git_branch_comparison(selected, direction, false, cx);
    }

    /// Central Git Graph compares complete committed tips in either direction.
    /// The existing Source Control comparator keeps its merge-base semantics.
    fn compare_git_center_branch_files(
        &mut self,
        selected: String,
        direction: CompareDirection,
        cx: &mut Context<Self>,
    ) {
        self.start_git_branch_comparison(selected, direction, true, cx);
    }

    fn start_git_branch_comparison(
        &mut self,
        selected: String,
        direction: CompareDirection,
        center: bool,
        cx: &mut Context<Self>,
    ) {
        if self.git_action_busy {
            self.git_action_status = "Finish current Git action before comparing branches".into();
            cx.notify();
            return;
        }
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        let scope = if center {
            self.git_history_options.git_diff_root.clone()
        } else {
            self.git_scope()
        };
        let intent = ComparisonIntent::Branch {
            selected: selected.clone(),
            direction,
            center,
        };
        if self.git_comparison_discovery.contains(
            generation,
            self.git_diff_request,
            &root,
            scope.as_deref(),
            &intent,
        ) {
            return;
        }
        self.advance_git_diff_request();
        let ticket = self.git_diff_request;
        self.git_branch_comparison = None;
        self.git_branch_compare_loading = true;
        self.git_graph_compare_center = center;
        self.git_graph_compare_all = false;
        self.git_graph_compare_selected = None;
        self.reset_center_branch_patch();
        self.git_graph_compare_scope = scope.clone();
        self.git_graph_compare_files_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.git_sidebar_compare_files_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.git_diff = None;
        self.git_diff_loading = true;
        if center {
            self.git_history_open = true;
        }
        self.model.set_status(format!(
            "Comparing HEAD and {selected} (read-only); see {}",
            if center {
                "Git Graph"
            } else {
                "Source Control"
            }
        ));
        if center {
            self.git_graph_selected_commit = None;
            self.git_graph_range_anchor = None;
        }
        let request = DiscoveryRequest::new(generation, ticket, root, scope, intent);
        if let Some(request) = self.git_comparison_discovery.enqueue(request) {
            self.start_git_comparison_discovery(request, cx);
        }
        cx.notify();
    }

    /// Install a complete immutable file inventory only for the active
    /// selection. Releasing the slot never releases a newer worker.
    fn start_git_comparison_discovery(
        &mut self,
        request: DiscoveryRequest,
        cx: &mut Context<Self>,
    ) {
        let task = request.clone();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { task.load() }).await;
            view.update(cx, |view, cx| {
                if !view.git_comparison_discovery.finish(&request) {
                    return;
                }
                let center = request.intent.center();
                if !request.cancelled()
                    && view.workspace_generation == request.generation
                    && view.git_diff_request == request.ticket
                    && view.git_graph_compare_center == center
                    && (!center
                        || (view.git_history_tab_open
                            && view.git_graph_compare_scope
                                == view.git_history_options.git_diff_root))
                {
                    view.git_branch_compare_loading = false;
                    view.git_diff_loading = false;
                    match result {
                        Ok((root, comparison)) => {
                            if let ComparisonIntent::Branch { selected, .. } = &request.intent {
                                view.model.set_status(format!(
                                    "Compared HEAD with {selected}: {} file(s) - {}",
                                    comparison.files.len(),
                                    if center {
                                        "Git Graph"
                                    } else {
                                        "Source Control"
                                    },
                                ));
                            }
                            let preview_first = center && !comparison.files.is_empty();
                            view.git_branch_comparison_root = Some(root);
                            view.git_diff = Some(comparison.summary());
                            view.git_branch_comparison = Some(Arc::new(comparison));
                            if preview_first {
                                view.preview_git_compared_file(0, false, cx);
                            }
                        }
                        Err(error) => {
                            let label = match &request.intent {
                                ComparisonIntent::Commit(_) => "Git commit comparison",
                                ComparisonIntent::CommitRange { .. } => {
                                    "Git commit range comparison"
                                }
                                ComparisonIntent::Branch { .. } => "Branch comparison",
                            };
                            let message = format!("{label} refused: {error}");
                            view.model.set_status(message.clone());
                            view.git_diff = Some(message);
                            view.git_branch_comparison = None;
                        }
                    }
                }
                if let Some(next) = view.git_comparison_discovery.start_next() {
                    view.start_git_comparison_discovery(next, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open the exact merge-base file in an immutable Git Original tab.
    /// A changed comparison or Workspace cannot install an obsolete result.
    fn open_git_compared_original_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(comparison) = self.git_branch_comparison.clone() else {
            self.model
                .set_status("Select a Git branch comparison first");
            cx.notify();
            return;
        };
        let Some(root) = self.git_branch_comparison_root.clone() else {
            return;
        };
        let generation = self.workspace_generation;
        self.git_original_request = self.git_original_request.wrapping_add(1);
        let request = self.git_original_request;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                open_compared_original_snapshot(&root, &comparison, index)
                    .map(|snapshot| (comparison, snapshot))
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_original_request != request {
                    return;
                }
                let result = result.and_then(|(comparison, snapshot)| {
                    let current = view.git_branch_comparison.as_ref().ok_or_else(|| {
                        "Git comparison changed; select a file again".to_owned()
                    })?;
                    if !Arc::ptr_eq(current, &comparison) {
                        return Err("Git comparison changed; select a file again".into());
                    }
                    view.git_original_tabs.open(snapshot)
                });
                match result {
                    Ok(_) => {
                        view.center_git_conflict_request = view.center_git_conflict_request.wrapping_add(1);
                        view.center_git_conflict = None;
                        view.uncover_workspace();
                        view.git_original_active = true;
                        view.mixed_panes.focus_pane(PaneSlot::Primary);
                        view.explorer_preview_active = false;
                        view.center_view = CenterView::Editor;
                        view.model.set_status(
                            "Opened immutable comparison-source Git original tab; editing and saving are disabled",
                        );
                    }
                    Err(error) => {
                        view.model.set_status(format!("Cannot open compared original: {error}"));
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn preview_git_compared_all(&mut self, cx: &mut Context<Self>) {
        use alera_gpui_desktop::git_committed_preview_queue::CommittedPreviewRequest;
        let Some(snapshot) = self.git_branch_comparison.clone() else {
            return;
        };
        let generation = self.workspace_generation;
        if snapshot.files.is_empty()
            || !self.comparison_snapshot_is_current(generation, &snapshot, true)
        {
            return;
        }
        if self.git_graph_compare_all
            && (self.git_graph_preview_queue.contains_all(
                generation,
                self.git_diff_request,
                &snapshot,
                true,
            ) || (!self.git_diff_loading && self.git_diff.is_some()))
        {
            return;
        }
        self.advance_git_diff_request();
        let ticket = self.git_diff_request;
        self.git_diff_loading = true;
        self.git_graph_compare_all = true;
        self.git_graph_compare_selected = None;
        self.reset_center_branch_viewport();
        self.git_graph_preview_cache.bind(generation, &snapshot);
        if let Some(preview) = self.git_graph_preview_cache.get_all(generation, &snapshot) {
            self.git_diff_loading = false;
            self.git_diff = Some(preview.text.clone());
            self.git_graph_compare_patch = preview.patch.clone();
            cx.notify();
            return;
        }
        let Some(root) = self.git_branch_comparison_root.clone() else {
            return;
        };
        let request = CommittedPreviewRequest::new_all(generation, ticket, root, snapshot, true);
        if let Some(request) = self.git_graph_preview_queue.enqueue(request) {
            self.start_git_compared_file_worker(request, cx);
        }
        cx.notify();
    }

    fn preview_git_compared_file(&mut self, index: usize, original: bool, cx: &mut Context<Self>) {
        use alera_gpui_desktop::git_committed_preview_queue::CommittedPreviewRequest;
        let Some(snapshot) = self.git_branch_comparison.clone() else {
            return;
        };
        let center = self.git_graph_compare_center;
        let generation = self.workspace_generation;
        if !self.compared_file_snapshot_is_current(generation, &snapshot, center, index) {
            return;
        }
        if !self.git_graph_compare_all
            && self.git_graph_preview_queue.contains(
                generation,
                self.git_diff_request,
                &snapshot,
                index,
                center,
                original,
            )
        {
            return;
        }
        self.advance_git_diff_request();
        let ticket = self.git_diff_request;
        self.git_diff_loading = true;
        self.git_graph_compare_all = false;
        self.git_graph_compare_selected = Some(index);
        self.reset_center_branch_viewport();
        if center && !original {
            self.git_graph_preview_cache.bind(generation, &snapshot);
            if let Some(preview) = self
                .git_graph_preview_cache
                .get(generation, &snapshot, index)
            {
                self.git_diff_loading = false;
                self.git_diff = Some(preview.text.clone());
                self.git_graph_compare_patch = preview.patch.clone();
                self.ensure_graph_full_preview(cx);
                cx.notify();
                return;
            }
        }
        let Some(root) = self.git_branch_comparison_root.clone() else {
            return;
        };
        let request = CommittedPreviewRequest::new(
            generation, ticket, root, snapshot, index, center, original,
        )
        .with_full(self.git_graph_compare_full);
        if let Some(request) = self.git_graph_preview_queue.enqueue(request) {
            self.start_git_compared_file_worker(request, cx);
        }
        cx.notify();
    }

    /// Keep the file ticket (and therefore its find/viewport owner) when
    /// adding the full-file projection. The already visible patch remains live.
    fn ensure_graph_full_preview(&mut self, cx: &mut Context<Self>) {
        use alera_gpui_desktop::git_committed_preview_queue::CommittedPreviewRequest;
        if !self.git_graph_compare_full
            || self.git_diff_loading
            || !self.git_graph_compare_patch.full_deferred()
        {
            return;
        }
        let (Some(snapshot), Some(index)) = (
            self.git_branch_comparison.clone(),
            self.git_graph_compare_selected,
        ) else {
            return;
        };
        let generation = self.workspace_generation;
        let ticket = self.git_diff_request;
        if !self.compared_file_snapshot_is_current(generation, &snapshot, true, index)
            || self
                .git_graph_preview_queue
                .contains(generation, ticket, &snapshot, index, true, false)
        {
            return;
        }
        let Some(root) = self.git_branch_comparison_root.clone() else {
            return;
        };
        let request =
            CommittedPreviewRequest::new(generation, ticket, root, snapshot, index, true, false)
                .with_full(true);
        if let Some(request) = self.git_graph_preview_queue.enqueue(request) {
            self.start_git_compared_file_worker(request, cx);
        }
        cx.notify();
    }

    /// Page navigation keeps the same file ticket and the visible old page
    /// until the new page has been verified. The worker owns all Git reads.
    fn request_graph_full_page(
        &mut self,
        page: usize,
        expected: &Arc<native_git_graph_compare_ui::CenterBranchPatch>,
        generation: u64,
        ticket: u64,
        cx: &mut Context<Self>,
    ) {
        self.request_graph_page(page, expected, generation, ticket, false, None, cx);
    }

    fn request_graph_search_page(
        &mut self,
        page: Option<usize>,
        expected: &Arc<native_git_graph_compare_ui::CenterBranchPatch>,
        generation: u64,
        ticket: u64,
        cx: &mut Context<Self>,
    ) {
        if self
            .git_graph_preview_queue
            .cancel_search_page_except(ticket, page)
        {
            cx.notify();
        }
        if let Some(page) = page {
            self.request_graph_page(page, expected, generation, ticket, true, None, cx);
        }
    }

    fn request_graph_page(
        &mut self,
        page: usize,
        expected: &Arc<native_git_graph_compare_ui::CenterBranchPatch>,
        generation: u64,
        ticket: u64,
        search: bool,
        change: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        use alera_gpui_desktop::git_committed_preview_queue::CommittedPreviewRequest;
        if self.workspace_generation != generation
            || self.git_diff_request != ticket
            || !self.git_graph_compare_full
            || self.git_diff_loading
            || !Arc::ptr_eq(&self.git_graph_compare_patch, expected)
            || expected
                .full_page
                .is_none_or(|info| page == info.page || page >= info.page_count())
        {
            return;
        }
        let (Some(snapshot), Some(index)) = (
            self.git_branch_comparison.clone(),
            self.git_graph_compare_selected,
        ) else {
            return;
        };
        if !self.compared_file_snapshot_is_current(generation, &snapshot, true, index)
            || self
                .git_graph_preview_queue
                .contains(generation, ticket, &snapshot, index, true, false)
        {
            return;
        }
        let Some(root) = self.git_branch_comparison_root.clone() else {
            return;
        };
        let request =
            CommittedPreviewRequest::new(generation, ticket, root, snapshot, index, true, false)
                .with_page(page);
        let request = if search {
            request.for_search_page()
        } else if let Some(change) = change {
            request.for_change_page(change)
        } else {
            request
        };
        if let Some(request) = self.git_graph_preview_queue.enqueue(request) {
            self.start_git_compared_file_worker(request, cx);
        }
        cx.notify();
    }

    fn start_git_compared_file_worker(
        &mut self,
        request: alera_gpui_desktop::git_committed_preview_queue::CommittedPreviewRequest,
        cx: &mut Context<Self>,
    ) {
        let base = if !request.all_files
            && request.full
            && !self.git_diff_loading
            && self.git_diff_request == request.ticket
            && !self.git_graph_compare_all
            && self.git_graph_compare_selected == Some(request.index)
            && self.compared_file_snapshot_is_current(
                request.generation,
                &request.snapshot,
                true,
                request.index,
            )
            && (self.git_graph_compare_patch.full_deferred() || request.page.is_some())
        {
            self.git_diff
                .clone()
                .map(|text| (text, self.git_graph_compare_patch.clone()))
        } else {
            None
        };
        let upgrading = base.is_some();
        let worker = request.clone();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    native_git_graph_compare_ui::CachedGraphPreview::load(&worker, base)
                })
                .await;
            view.update(cx, |view, cx| {
                // Always acknowledge the worker's exit, even when its UI
                // ticket has expired; the execution slot belongs to it.
                if !view.git_graph_preview_queue.finish(&request) {
                    return;
                }
                let search_page_current = !request.is_search_page()
                    || (view.git_graph_compare_full
                        && view
                            .git_compare_find
                            .get(&native_git_compare_viewport::CompareViewportOwner::Graph(
                                request.ticket,
                            ))
                            .is_some_and(|find| find.wants_page(request.page, cx)));
                let target_current = if request.all_files {
                    view.git_graph_compare_all
                        && view.comparison_snapshot_is_current(
                            request.generation,
                            &request.snapshot,
                            request.center,
                        )
                } else {
                    !view.git_graph_compare_all
                        && view.compared_file_snapshot_is_current(
                            request.generation,
                            &request.snapshot,
                            request.center,
                            request.index,
                        )
                };
                if !request.cancelled()
                    && search_page_current
                    && view.git_diff_request == request.ticket
                    && target_current
                {
                    view.git_diff_loading = false;
                    match result {
                        Ok(preview) => {
                            view.git_diff = Some(preview.text.clone());
                            if request.center {
                                if request.all_files {
                                    view.git_graph_preview_cache.insert_all(
                                        request.generation,
                                        &request.snapshot,
                                        preview.clone(),
                                    );
                                    view.git_graph_compare_all = true;
                                    view.git_graph_compare_selected = None;
                                } else {
                                    if !request.original {
                                        view.git_graph_preview_cache.insert(
                                            request.generation,
                                            &request.snapshot,
                                            request.index,
                                            preview.clone(),
                                            preview.retained_bytes,
                                        );
                                    }
                                    view.git_graph_compare_all = false;
                                    view.git_graph_compare_selected = Some(request.index);
                                }
                                if request.page.is_some() {
                                    // The key identifies a layout, not a page. Never
                                    // reuse a viewport's old rows or search index.
                                    let owner =
                                        native_git_compare_viewport::CompareViewportOwner::Graph(
                                            request.ticket,
                                        );
                                    view.restore_compare_page(
                                        owner,
                                        request.change_ordinal,
                                        &preview.patch,
                                        view.git_graph_compare_split,
                                    );
                                }
                                view.git_graph_compare_patch = preview.patch.clone();
                                if !upgrading {
                                    view.git_graph_compare_scroll
                                        .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                                }
                            }
                        }
                        Err(error) => {
                            let message = format!("Git comparison file preview refused: {error}");
                            if upgrading {
                                if request.is_search_page() {
                                    if let Some(find) = view.git_compare_find.get(
                                        &native_git_compare_viewport::CompareViewportOwner::Graph(
                                            request.ticket,
                                        ),
                                    ) {
                                        find.reject_page(request.page, cx);
                                    }
                                }
                                view.model.set_status(message);
                                if request.page.is_none() {
                                    view.git_graph_compare_full = false;
                                }
                            } else {
                                view.git_diff = Some(message.clone());
                                if request.center {
                                    view.git_graph_compare_patch = Arc::new(
                                        native_git_graph_compare_ui::CenterBranchPatch::parse(
                                            &message,
                                        ),
                                    );
                                    view.git_graph_compare_scroll
                                        .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                                }
                            }
                        }
                    }
                    cx.notify();
                }
                if request.is_search_page() && !search_page_current {
                    cx.notify();
                }
                if let Some(next) = view.git_graph_preview_queue.start_next() {
                    let next_current = if next.all_files {
                        view.git_graph_compare_all
                            && view.comparison_snapshot_is_current(
                                next.generation,
                                &next.snapshot,
                                next.center,
                            )
                    } else {
                        !view.git_graph_compare_all
                            && view.compared_file_snapshot_is_current(
                                next.generation,
                                &next.snapshot,
                                next.center,
                                next.index,
                            )
                    };
                    if view.git_diff_request == next.ticket && next_current {
                        view.start_git_compared_file_worker(next, cx);
                    } else {
                        view.git_graph_preview_queue.finish(&next);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Explicit commit preview uses the same scoped immutable file navigator
    /// from both central history and the sidebar context menu.
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    fn preview_git_graph_commit(&mut self, oid: String, cx: &mut Context<Self>) {
        self.git_graph_range_anchor = None;
        if !self.git_history_tab_open || !self.git_graph_center_open {
            self.open_center_git_graph(cx);
        }
        let intent = ComparisonIntent::Commit(oid.clone());
        self.preview_git_graph_selection(oid, intent, cx);
    }

    fn preview_git_graph_selection(
        &mut self,
        oid: String,
        intent: ComparisonIntent,
        cx: &mut Context<Self>,
    ) {
        let root = self.model.root().to_path_buf();
        let scope = self.git_history_options.git_diff_root.clone();
        let generation = self.workspace_generation;
        if self.git_comparison_discovery.contains(
            generation,
            self.git_diff_request,
            &root,
            scope.as_deref(),
            &intent,
        ) {
            return;
        }
        self.git_graph_selected_commit = Some(oid);
        self.advance_git_diff_request();
        let ticket = self.git_diff_request;
        self.git_branch_comparison = None;
        self.git_branch_compare_loading = true;
        self.git_graph_compare_center = true;
        self.git_graph_compare_all = false;
        self.git_graph_compare_selected = None;
        self.reset_center_branch_patch();
        self.git_graph_compare_scope = scope.clone();
        self.git_graph_compare_files_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.git_diff = None;
        self.git_diff_loading = true;
        let request = DiscoveryRequest::new(generation, ticket, root, scope, intent);
        if let Some(request) = self.git_comparison_discovery.enqueue(request) {
            self.start_git_comparison_discovery(request, cx);
        }
        cx.notify();
    }

    /// Match Classic's Source Control action menu without bypassing the
    /// Native Git writer, snapshot bounds, or existing two-click confirmation.
    fn run_git_source_control_menu_action(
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
    fn run_classic_primary_git_action(&mut self, cx: &mut Context<Self>) {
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

    fn run_git_action(&mut self, action: GitUiAction, cx: &mut Context<Self>) {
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

    /// Cancel the read-only AI Commit request without changing Git data.
    fn cancel_ai_commit_generation(&mut self) {
        self.git_ai_generate_cancel.store(true, Ordering::Release);
        self.git_ai_generate_request = self.git_ai_generate_request.wrapping_add(1);
        self.git_ai_generate_loading = false;
    }

    /// Explicit user-triggered AI generation. Host owns the settings; CLI
    /// enforces read-only Agent policy and never auto-commits anything.
    fn generate_ai_commit_message(&mut self, cx: &mut Context<Self>) {
        if self.git_ai_generate_loading {
            self.cancel_ai_commit_generation();
            self.git_action_status =
                "AI Commit generation cancelled; waiting for Agent shutdown".into();
            cx.notify();
            return;
        }
        if self.git_action_busy || self.git_ai_prompt_loading {
            self.git_action_status = "Finish the current Git action or prompt preview first".into();
            cx.notify();
            return;
        }
        let Some(preview) = self.git_ai_prompt_preview.clone() else {
            self.git_action_status = "Preview staged AI prompt before generating".into();
            cx.notify();
            return;
        };
        let initial_message = self.git_commit_input.read(cx).query().to_owned();
        let workspace = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        let current = self.git_ai_generate_request.wrapping_add(1);
        self.git_ai_generate_cancel.store(true, Ordering::Release);
        let cancelled = Arc::new(AtomicBool::new(false));
        self.git_ai_generate_cancel = Arc::clone(&cancelled);
        self.git_ai_generate_request = current;
        self.git_ai_generate_loading = true;
        self.git_action_status =
            "Generating AI Commit with Classic settings; read-only Agent, no automatic commit..."
                .into();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                let bridge = RuntimeCliBridge::discover().map_err(|e| e.to_string())?;
                bridge.generate_ai_commit(&workspace, &preview, &cancelled)
                    .map_err(|e| e.to_string())
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.git_ai_generate_request != current
                {
                    return;
                }
                view.git_ai_generate_loading = false;
                view.git_ai_prompt_preview = None;
                match result {
                    Ok(GeneratedAiCommit { text, agent_label, .. }) => {
                        let input = view.git_commit_input.read(cx);
                        view.git_action_status = if !is_commit_suggestion_target_current(
                            &initial_message, input.query(), input.composing(),
                        ) {
                            "AI suggestion not applied: commit message was being edited during generation".into()
                        } else if !view.git_commit_input.update(cx, |input, cx| input.set_query(&text, cx)) {
                            "AI suggestion not applied: commit message exceeds the editor limit or is invalid".into()
                        } else {
                            format!("AI Commit suggestion generated by {agent_label} using Classic settings. Review before committing.")
                        };
                    }
                    Err(error) => {
                        view.git_action_status = format!(
                            "AI Commit generation unavailable: {error}"
                        );
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn prepare_staged_ai_prompt(&mut self, cx: &mut Context<Self>) {
        self.cancel_ai_commit_generation();
        if self.git_ai_prompt_loading {
            self.git_ai_prompt_request = self.git_ai_prompt_request.wrapping_add(1);
            self.git_ai_prompt_loading = false;
            self.git_ai_prompt_preview = None;
            self.git_action_status = "Cancelled pending staged AI prompt preview".into();
            cx.notify();
            return;
        }
        if self.git_action_busy {
            self.git_action_status = "Finish the current Git operation first".into();
            cx.notify();
            return;
        }
        let root = self.git_root().to_path_buf();
        let generation = self.workspace_generation;
        self.git_ai_prompt_request = self.git_ai_prompt_request.wrapping_add(1);
        let request = self.git_ai_prompt_request;
        self.git_ai_prompt_preview = None;
        self.git_ai_prompt_loading = true;
        self.git_action_status =
            "Preparing read-only staged AI prompt using shared Rust Core...".into();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    prepare_staged_commit_prompt(&root, "").map_err(|error| error.to_string())
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_ai_prompt_request != request
                {
                    return;
                }
                view.git_ai_prompt_loading = false;
                match result {
                    Ok(plan) => {
                        view.git_action_status = format!(
                            "AI prompt prepared from {} staged file(s).",
                            plan.staged_files
                        );
                        view.git_ai_prompt_preview = Some(plan);
                        if view.git_ai_auto_generate_after_preview {
                            view.git_ai_auto_generate_after_preview = false;
                            view.generate_ai_commit_message(cx);
                        }
                    }
                    Err(error) => {
                        view.git_ai_auto_generate_after_preview = false;
                        view.git_ai_prompt_preview = None;
                        view.git_action_status = format!("AI prompt preview unavailable: {error}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_git_original_tab(
        &mut self,
        relative: PathBuf,
        area: GitChangeArea,
        cx: &mut Context<Self>,
    ) {
        self.git_original_request = self.git_original_request.wrapping_add(1);
        let request = self.git_original_request;
        let generation = self.workspace_generation;
        let root = self.git_root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    alera_gpui_desktop::git_inspect::read_git_original_snapshot(
                        &root, &relative, area,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_original_request != request {
                    return;
                }
                match result.and_then(|mut snapshot| {
                    snapshot.relative = view.git_workspace_path(&snapshot.relative);
                    view.git_original_tabs.open(snapshot)
                }) {
                    Ok(_) => {
                        // Read-only Git versions do not enter NativeEditor at
                        // all and cannot become Save/Save As, draft or PTY tabs.
                        view.center_git_conflict_request =
                            view.center_git_conflict_request.wrapping_add(1);
                        view.center_git_conflict = None;
                        view.active_git_compare_tab = None;
                        view.active_branch_range_tab = None;
                        view.active_working_diff = None;
                        view.markdown_previews.active = None;
                        view.uncover_workspace();
                        view.git_original_active = true;
                        view.explorer_preview_active = false;
                        view.center_view = CenterView::Editor;
                        view.model.set_status(
                            "Opened immutable Git original; editing and saving are disabled",
                        );
                    }
                    Err(error) => view
                        .model
                        .set_status(format!("Cannot open Git original: {error}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn copy_git_original_to_scratch(&mut self, cx: &mut Context<Self>) {
        let Some(original) = self.git_original_tabs.active().cloned() else {
            self.model
                .set_status("Select a Git original read-only tab first");
            cx.notify();
            return;
        };
        if !self.git_original_active {
            self.model
                .set_status("Focus the Git original tab before copying to scratch");
            cx.notify();
            return;
        }
        let text = original.snapshot.content;
        let root = self.model.root().to_path_buf();
        let result = if let Some(owner) = self.focused_editor() {
            owner
                .update(cx, |editor, cx| {
                    editor.open_scratch_with_text(&root, &text, cx)
                })
                .map(|_| ())
        } else {
            let mut tabs = EditorTabs::new(self.draft_store());
            tabs.open_scratch(&root)
                .and_then(|_| {
                    tabs.document_mut()
                        .ok_or_else(|| std::io::Error::other("New scratch document unavailable"))?
                        .replace(None, &text)
                })
                .map(|_| {
                    self.install_editor(tabs, cx);
                })
        };
        match result {
            Ok(()) => {
                self.git_original_active = false;
                self.explorer_preview_active = false;
                self.center_view = CenterView::Editor;
                self.model.set_status(
                    "Git original copied to editable scratch; Save As to create a worktree file",
                );
            }
            Err(error) => self
                .model
                .set_status(format!("Cannot copy Git revision into scratch: {error}")),
        }
        cx.notify();
    }

    fn focus_git_original_tab(&mut self, instance: u64, cx: &mut Context<Self>) {
        if self.git_original_tabs.activate(instance) {
            self.mixed_panes.focus_pane(PaneSlot::Primary);
            self.clear_dashboard_popup_state();
            self.global_agent_maximized = false;
            self.uncover_workspace();
            self.global_agent_history_open = false;
            self.git_original_active = true;
            self.explorer_preview_active = false;
            self.center_view = CenterView::Editor;
            cx.notify();
        }
    }

    fn close_git_original_tab(&mut self, instance: u64, cx: &mut Context<Self>) {
        if self.git_original_tabs.close(instance) {
            if self.git_original_tabs.active().is_none() {
                self.git_original_active = false;
            }
            cx.notify();
        }
    }

    fn explorer_copy_action(
        &mut self,
        _: &ExplorerCopy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.set_explorer_clipboard(ExplorerClipboardMode::Copy, cx);
        }
    }

    fn git_copy_files_action(
        &mut self,
        _: &GitCopyFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Git
            && self.git_keyboard_focus.is_focused(window)
        {
            self.set_git_file_clipboard(None, ExplorerClipboardMode::Copy, cx);
        }
    }

    fn git_cut_files_action(
        &mut self,
        _: &GitCutFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Git
            && self.git_keyboard_focus.is_focused(window)
        {
            self.set_git_file_clipboard(None, ExplorerClipboardMode::Cut, cx);
        }
    }

    fn git_paste_files_action(
        &mut self,
        _: &GitPasteFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Git
            && self.git_keyboard_focus.is_focused(window)
        {
            self.paste_git_at_selection(cx);
        }
    }

    fn explorer_cut_action(
        &mut self,
        _: &ExplorerCut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.set_explorer_clipboard(ExplorerClipboardMode::Cut, cx);
        }
    }

    fn explorer_paste_action(
        &mut self,
        _: &ExplorerPaste,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.paste_explorer_clipboard(cx);
        }
    }

    fn explorer_rename_action(
        &mut self,
        _: &ExplorerRename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.begin_explorer_action(ExplorerAction::Rename, window, cx);
        }
    }

    fn explorer_delete_action(
        &mut self,
        _: &ExplorerDelete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            // Existing explicit confirmation still protects deletion.
            self.begin_explorer_action(ExplorerAction::Delete, window, cx);
        }
    }

    fn explorer_refresh_action(
        &mut self,
        _: &ExplorerRefresh,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.run_explorer_menu_action(ExplorerMenuAction::Refresh, window, cx);
        }
    }

    /// Exactly the rows rendered by the active Explorer view, so keyboard
    /// navigation cannot select a filtered-out or collapsed file.
    fn visible_explorer_paths(&self, cx: &Context<Self>) -> Vec<PathBuf> {
        let query = self
            .explorer_filter_input
            .read(cx)
            .query()
            .trim()
            .to_owned();
        if !query.is_empty() {
            return self
                .file_index
                .as_ref()
                .filter(|index| index.root() == self.model.root())
                .map(|index| index.search_explorer(&query, 200))
                .unwrap_or_default()
                .into_iter()
                .map(|hit| hit.path)
                .collect();
        }
        if self.tree_mode {
            if let Some(tree) = &self.tree {
                return tree
                    .rows()
                    .iter()
                    .map(|row| self.model.root().join(&row.relative_path))
                    .collect();
            }
        }
        self.model
            .entries()
            .iter()
            .map(|entry| entry.path.clone())
            .collect()
    }

    fn navigate_explorer_keyboard(
        &mut self,
        direction: ExplorerNavigation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible = self.visible_explorer_paths(cx);
        if visible.is_empty() {
            // Empty filter results keep keyboard focus in the editable
            // search field so the user can immediately correct the query.
            return;
        }
        if !self.explorer_keyboard_focus.is_focused(window) {
            // A permanent Classic-style filter must be usable without a
            // mouse: Down leaves the search box for the matching rows.
            // Never steal an unfinished Windows IME composition.
            let from_filter = {
                let input = self.explorer_filter_input.read(cx);
                input.focus_handle(cx).is_focused(window) && !input.composing()
            };
            if direction != ExplorerNavigation::Next || !from_filter {
                return;
            }
            window.focus(&self.explorer_keyboard_focus, cx);
        }
        if let Some(path) = self.explorer_multi_selection.navigate(
            self.explorer_selection.as_deref(),
            &visible,
            direction,
        ) {
            if let Some(index) = self
                .explorer_multi_selection
                .visible_row_index(&path, &visible)
            {
                // Resolve against the complete virtual list, including rows
                // that have not been painted. Keep already visible rows still.
                self.active_explorer_scroll(cx)
                    .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
            }
            self.explorer_selection = Some(path);
            self.explorer_context_menu = None;
            cx.notify();
        }
    }

    fn explorer_up_action(&mut self, _: &ExplorerUp, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate_explorer_keyboard(ExplorerNavigation::Previous, window, cx);
    }

    fn explorer_down_action(
        &mut self,
        _: &ExplorerDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_explorer_keyboard(ExplorerNavigation::Next, window, cx);
    }

    fn explorer_first_action(
        &mut self,
        _: &ExplorerFirst,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_explorer_keyboard(ExplorerNavigation::First, window, cx);
    }

    fn explorer_last_action(
        &mut self,
        _: &ExplorerLast,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_explorer_keyboard(ExplorerNavigation::Last, window, cx);
    }

    fn explorer_open_action(
        &mut self,
        _: &ExplorerOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer_keyboard_focus.is_focused(window) {
            return;
        }
        let Some(path) = self.explorer_selection.clone() else {
            return;
        };
        if !self.visible_explorer_paths(cx).contains(&path) {
            self.model
                .set_status("Selected Explorer row is no longer visible");
            cx.notify();
            return;
        }
        let target =
            ExplorerFiles::new(self.model.root()).and_then(|files| files.reveal_target(&path));
        match target {
            Ok(path) if path.is_file() => self.click_explorer_file(&path, true, window, cx),
            Ok(path) if path.is_dir() => {
                self.open_explorer_folder(&path, cx);
                cx.notify();
            }
            Ok(_) => {
                self.model
                    .set_status("Selected Explorer item is unsupported");
                cx.notify();
            }
            Err(error) => {
                self.model
                    .set_status(format!("Cannot open Explorer item: {error}"));
                cx.notify();
            }
        }
    }

    fn explorer_preview_action(
        &mut self,
        _: &ExplorerPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer_keyboard_focus.is_focused(window) {
            return;
        }
        let Some(path) = self.explorer_selection.clone() else {
            return;
        };
        if !self.visible_explorer_paths(cx).contains(&path) {
            self.model
                .set_status("Selected Explorer row is no longer visible");
            cx.notify();
            return;
        }
        match ExplorerFiles::new(self.model.root()).and_then(|files| files.reveal_target(&path)) {
            Ok(path) if path.is_file() => self.click_explorer_file(&path, false, window, cx),
            Ok(_) => {}
            Err(error) => {
                self.model
                    .set_status(format!("Cannot preview Explorer item: {error}"));
                cx.notify();
            }
        }
    }

    fn explorer_new_file_action(
        &mut self,
        _: &ExplorerNewFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.begin_explorer_action(ExplorerAction::NewFile, window, cx);
        }
    }

    fn explorer_new_folder_action(
        &mut self,
        _: &ExplorerNewFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.explorer_keyboard_focus.is_focused(window) {
            self.begin_explorer_action(ExplorerAction::NewFolder, window, cx);
        }
    }

    fn explorer_select_all_action(
        &mut self,
        _: &ExplorerSelectAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer_keyboard_focus.is_focused(window) {
            return;
        }
        let visible = self.visible_explorer_paths(cx);
        let count = self.explorer_multi_selection.select_visible_all(&visible);
        self.explorer_selection = self
            .explorer_multi_selection
            .top_level_paths()
            .last()
            .cloned();
        self.model.set_status(format!(
            "Selected {count} of {} visible Explorer item(s)",
            visible.len()
        ));
        cx.notify();
    }

    fn toggle_file_search_action(
        &mut self,
        _: &ToggleFileSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_file_search(window, cx);
    }

    fn open_global_agent_history_action(
        &mut self,
        _: &OpenGlobalAgentHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_global_agent_history(window, cx);
    }

    fn toggle_content_search_action(
        &mut self,
        _: &ToggleContentSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_content_search_panel(window, cx);
    }

    fn run_content_search_action(
        &mut self,
        _: &RunContentSearch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Search {
            self.search_project_contents(cx);
        }
    }

    fn find_text_references_action(
        &mut self,
        _: &FindTextReferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_language_navigation(
            alera_gpui_desktop::native_language_server::NavigationKind::References,
            window,
            cx,
        );
    }

    fn toggle_file_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_open.is_some() {
            self.close_quick_open_dialog(window, cx);
            return;
        }
        if self.settings_section.is_some() {
            return;
        }
        if self.explorer_action.is_some() {
            self.cancel_explorer_action(cx);
            window.close_dialog(cx);
        }
        self.cancel_implicit_code_open();
        let input = cx.new(QuickOpenInput::new);
        self.quick_open_selected_index = 0;
        self.quick_open_selection_query.clear();
        self.quick_open_results_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        cx.observe_in(&input, window, |view, observed, window, cx| {
            if !view
                .quick_open
                .as_ref()
                .is_some_and(|current| current.entity_id() == observed.entity_id())
            {
                return;
            }
            let query = observed.read(cx).query().to_owned();
            if view.quick_open_selection_query != query {
                view.cancel_implicit_code_open();
                view.quick_open_query_changed(query, window, cx);
            }
            cx.notify();
        })
        .detach();
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.quick_open = Some(input);
        self.quick_open_path.clear();
        // Ignored files change without a Git event, so look again each time.
        self.quick_open_index.mark_dirty();
        self.ensure_quick_open_index(cx);
        self.open_kit_quick_open_dialog(window, cx);
        cx.notify();
    }

    /// Shared, bounded asynchronous index for Ctrl+P and Classic Explorer's
    /// persistent fuzzy filter. The render pass never scans the filesystem.
    fn ensure_file_index(&mut self, cx: &mut Context<Self>) {
        if (self.file_index_dirty
            || self
                .file_index
                .as_ref()
                .is_none_or(|index| index.root() != self.model.root()))
            && !self.file_index_loading
        {
            let root = self.model.root().to_path_buf();
            let generation = self.workspace_generation;
            let options = self.explorer_visibility;
            self.file_index_request = self.file_index_request.wrapping_add(1);
            let request = self.file_index_request;
            self.file_index_loading = true;
            self.file_index_dirty = false;
            cx.spawn(async move |view, cx| {
                let result = cx
                    .background_spawn(async move {
                        WorkspaceFileIndex::scan_with_options(&root, options)
                    })
                    .await;
                view.update(cx, |view, cx| {
                    if view.workspace_generation != generation
                        || view.file_index_request != request
                        || view.explorer_visibility != options
                    {
                        return;
                    }
                    view.file_index_loading = false;
                    match result {
                        Ok(index) => {
                            let selection = view.quick_open_selection(cx);
                            view.file_index = Some(Arc::new(index));
                            view.restore_quick_open_selection(selection);
                        }
                        Err(error) => view
                            .model
                            .set_status(format!("Quick Open scan failed: {error}")),
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Open Classic's dedicated Search panel using the existing safe
    /// cross-worktree content-search engine. Switching tabs retains results;
    /// changing workspaces still invalidates in-flight searches.
    fn open_content_search_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::Search;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        if self.content_query.is_none() {
            self.content_query =
                Some(cx.new(|cx| QuickOpenInput::with_placeholder("Search in files…", cx)));
        }
        if self.content_search_subscriptions.is_empty() {
            self.install_content_search_observers(cx);
        }
        if let Some(input) = &self.content_query {
            window.focus(&input.read(cx).focus_handle(cx), cx);
        }
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    /// Select the current Agent context in the right sidebar only.
    fn open_agent_context_panel(&mut self, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::AgentContext;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    /// Only dismiss transient controls. Keep the search results, drafts and
    /// durable uncertain-launch/Resume request IDs intact across navigation.
    fn clear_dashboard_popup_state(&mut self) {
        if self.global_agent_transcript_target.is_some() {
            self.close_original_conversation();
        }
        self.global_agent_create_picker = None;
        self.global_agent_create_ack_armed = false;
        self.global_agent_history_resume_expanded = None;
        self.global_agent_history_resume_armed = None;
        self.global_agent_history_clear_armed = false;
    }

    /// Show the global Dashboard inside the center workspace, preserving
    /// both existing sidebars and the selected Editor/Terminal tabs.
    fn open_global_agent_dashboard(&mut self, cx: &mut Context<Self>) {
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = true;
        self.global_agent_history_open = false;
        self.agent_activity.refresh_soon();
        self.refresh_terminals(cx);
        self.refresh_host_tab_pins(cx);
        cx.notify();
    }

    /// Search historical Agent sessions in the center content area, without
    /// expanding/overwriting the user's right sidebar or starting any Agent.
    fn open_global_agent_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = true;
        self.global_agent_history_open = true;
        self.global_agent_history_filters_expanded = false;
        self.explorer_context_menu = None;
        window.focus(
            &self.global_agent_history_input.read(cx).focus_handle(cx),
            cx,
        );
        cx.notify();
    }

    fn open_references_panel(&mut self, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::References;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    /// Startup Git remote lookup is not on the window creation path: even a
    /// simple Git config query may spawn a process on Windows/Dropbox.
    /// Explicit user review actions still use their existing fresh lookup.
    fn discover_review_url_in_background(&mut self, cx: &mut Context<Self>) {
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let found = cx.background_spawn(async move {
                alera_core::git::repository_remote_url(&root.to_string_lossy())
                    .map_err(|error| error.to_string())
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                match found {
                    Ok(Some(remote)) => {
                        view.review_browser_url = repository_pull_requests_url(&remote);
                        view.review_browser_error = if view.review_browser_url.is_none() {
                            Some("This Git remote cannot be mapped safely to a GitHub, Gitea or GitLab review URL".into())
                        } else {
                            None
                        };
                    }
                    Ok(None) => {
                        view.review_browser_url = None;
                        view.review_browser_error = Some("This workspace has no Git remote".into());
                    }
                    Err(error) => {
                        view.review_browser_url = None;
                        view.review_browser_error =
                            Some(format!("Cannot inspect Git remote: {error}"));
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Read-only review entry until Native's provider-authenticated API
    /// controller is connected. This never stores credentials or fetches a PR.
    fn refresh_review_browser_url(&mut self) {
        let root = self.model.root().to_string_lossy().into_owned();
        match alera_core::git::repository_remote_url(&root) {
            Ok(Some(remote)) => {
                self.review_browser_url = repository_pull_requests_url(&remote);
                self.review_browser_error = if self.review_browser_url.is_none() {
                    Some("This Git remote cannot be mapped safely to a GitHub, Gitea or GitLab review URL".into())
                } else {
                    None
                };
            }
            Ok(None) => {
                self.review_browser_url = None;
                self.review_browser_error = Some("This workspace has no Git remote".into());
            }
            Err(error) => {
                self.review_browser_url = None;
                self.review_browser_error = Some(format!("Cannot inspect Git remote: {error}"));
            }
        }
    }

    fn open_pull_requests_panel(&mut self, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::PullRequests;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        self.refresh_review_browser_url();
        self.refresh_pull_request_list(false, cx);
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    fn open_pull_requests_in_browser(&mut self, cx: &mut Context<Self>) {
        self.refresh_review_browser_url();
        if let Some(url) = &self.review_browser_url {
            cx.open_url(url);
        } else if let Some(error) = &self.review_browser_error {
            self.model
                .set_status(format!("Cannot open Pull Requests: {error}"));
        }
        cx.notify();
    }

    /// Find whole-identifier text occurrences in saved workspace files.
    /// No LSP provider is connected yet; this cannot distinguish definitions,
    /// comments, strings, shadowing or language-specific symbols.
    fn find_text_references(&mut self, cx: &mut Context<Self>) {
        self.semantic_navigation.reset();
        self.open_references_panel(cx);
        let Some(owner) = self.focused_editor() else {
            self.references_error =
                Some("Open an Editor file, select a symbol, then run Find Text References".into());
            cx.notify();
            return;
        };
        let (path, symbol) = {
            let editor = owner.read(cx);
            let document = editor.document();
            (
                document.path().map(Path::to_path_buf),
                identifier_at_cursor(document.content(), document.selection(), document.cursor()),
            )
        };
        let Some(path) = path.filter(|path| path.starts_with(self.model.root())) else {
            self.references_error =
                Some("Find Text References requires a saved file inside this workspace".into());
            cx.notify();
            return;
        };
        let _ = path; // The root and identifier, not a user's absolute path, define the scan.
        let Some(symbol) = symbol else {
            self.references_error =
                Some("Select a single identifier or place the Editor caret on a symbol".into());
            cx.notify();
            return;
        };
        self.references_request = self.references_request.wrapping_add(1);
        let ticket = self.references_request;
        let workspace_generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        self.references_symbol = Some(symbol.clone());
        self.clear_reference_search_matches();
        self.references_truncated = false;
        self.references_error = None;
        self.references_loading = true;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut result =
                        search_worktree_contents(&root, &symbol, WorktreeContentScope::Current)?;
                    result.matches.retain(|hit| {
                        is_whole_identifier_hit(&hit.hit.snippet, hit.hit.column, &symbol)
                    });
                    Ok::<_, std::io::Error>(result)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != workspace_generation
                    || view.references_request != ticket
                {
                    return;
                }
                view.references_loading = false;
                match result {
                    Ok(found) => {
                        view.references_matches = Arc::new(found.matches);
                        view.references_truncated = found.truncated;
                        view.references_error = None;
                    }
                    Err(error) => {
                        view.clear_reference_search_matches();
                        view.references_truncated = false;
                        view.references_error =
                            Some(format!("Text reference scan failed: {error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn clear_content_search_matches(&mut self) {
        self.content_collapsed_files.clear();
        self.content_collapsed_dirs.clear();
        self.content_matches = Arc::default();
        self.content_results_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
    }

    fn clear_reference_search_matches(&mut self) {
        self.references_matches = Arc::default();
        self.references_results_scroll
            .set_offset(gpui::point(px(0.), px(0.)));
    }

    fn clear_text_references(&mut self, cx: &mut Context<Self>) {
        self.references_request = self.references_request.wrapping_add(1);
        self.references_symbol = None;
        self.clear_reference_search_matches();
        self.references_loading = false;
        self.references_error = None;
        self.references_truncated = false;
        cx.notify();
    }

    fn refresh_content_search_options(&mut self, cx: &mut Context<Self>) {
        if self
            .content_query
            .as_ref()
            .is_some_and(|input| !input.read(cx).query().is_empty())
        {
            self.search_project_contents(cx);
        } else {
            cx.notify();
        }
    }

    fn render_grouped_content_results(
        &self,
        matches: Arc<Vec<WorktreeContentMatch>>,
        generation: u64,
        all_worktrees: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let collapsed = self.content_collapsed_files.clone();
        let collapsed_dirs = self.content_collapsed_dirs.clone();
        let tree = self.content_view_as_tree;
        let rows = content_display_rows(&matches, &collapsed, &collapsed_dirs, tree, all_worktrees);
        gpui::uniform_list(
            "content-search-virtual",
            rows.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let row = rows.get(i)?.clone();
                        let snapshot = Arc::clone(&matches);
                        let height = px(GROUPED_CONTENT_ROW_HEIGHT);
                        Some(match row {
                            ContentDisplayRow::Directory {
                                key,
                                first,
                                count,
                                depth,
                            } => {
                                let hit = matches.get(first)?;
                                let is_collapsed = collapsed_dirs.contains(&key);
                                let name = key
                                    .1
                                    .file_name()
                                    .map(|part| part.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| {
                                        hit.branch
                                            .clone()
                                            .unwrap_or_else(|| hit.root.display().to_string())
                                    });
                                let detail = format!("{} · {}", key.1.display(), hit.label());
                                gpui_kit::component::list::ListItem::new((
                                    "content-search-directory",
                                    i,
                                ))
                                .w_full()
                                .min_w_0()
                                .h(height)
                                .pl(px(4. + 14. * depth.min(12) as f32))
                                .pr_1()
                                .py_0()
                                .accessibility_label(detail.clone())
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(detail.clone())
                                        .build(window, cx)
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(icon(
                                            if is_collapsed {
                                                UiIcon::ChevronRight
                                            } else {
                                                UiIcon::ChevronDown
                                            },
                                            12.,
                                            MUTED,
                                        ))
                                        .child(icon(
                                            if is_collapsed {
                                                UiIcon::Folder
                                            } else {
                                                UiIcon::FolderOpen
                                            },
                                            14.,
                                            MUTED,
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(count.to_string()),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.workspace_generation != generation
                                        || !Arc::ptr_eq(&this.content_matches, &snapshot)
                                        || !this.content_view_as_tree
                                    {
                                        return;
                                    }
                                    if !this.content_collapsed_dirs.remove(&key) {
                                        this.content_collapsed_dirs.insert(key.clone());
                                    }
                                    cx.notify();
                                }))
                                .into_any_element()
                            }
                            ContentDisplayRow::File {
                                first,
                                count,
                                depth,
                            } => {
                                let hit = matches.get(first)?;
                                let key = content_file_key(hit);
                                let is_collapsed = collapsed.contains(&key);
                                let name = hit
                                    .hit
                                    .path
                                    .file_name()
                                    .map(|part| part.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| hit.hit.path.display().to_string());
                                let parent = hit
                                    .hit
                                    .path
                                    .parent()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default();
                                let detail =
                                    format!("{} · {}", hit.hit.path.display(), hit.label());
                                let subtitle = if tree {
                                    String::new()
                                } else if all_worktrees {
                                    format!(
                                        "{} · {}",
                                        hit.branch.as_deref().unwrap_or("worktree"),
                                        parent
                                    )
                                } else {
                                    parent
                                };
                                gpui_kit::component::list::ListItem::new((
                                    "content-search-file",
                                    first,
                                ))
                                .w_full()
                                .min_w_0()
                                .h(height)
                                .pl(px(4. + 14. * depth.min(12) as f32))
                                .pr_1()
                                .py_0()
                                .accessibility_label(detail.clone())
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(detail.clone())
                                        .build(window, cx)
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(icon(
                                            if is_collapsed {
                                                UiIcon::ChevronRight
                                            } else {
                                                UiIcon::ChevronDown
                                            },
                                            12.,
                                            MUTED,
                                        ))
                                        .child(explorer_file_icon_element(
                                            &name, false, false, 14., MUTED,
                                        ))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(name),
                                        )
                                        .when(!tree, |row| {
                                            row.child(
                                                div()
                                                    .min_w_0()
                                                    .flex_1()
                                                    .truncate()
                                                    .text_xs()
                                                    .text_color(rgb(MUTED))
                                                    .child(subtitle),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(count.to_string()),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.workspace_generation != generation
                                        || !Arc::ptr_eq(&this.content_matches, &snapshot)
                                    {
                                        return;
                                    }
                                    if !this.content_collapsed_files.remove(&key) {
                                        this.content_collapsed_files.insert(key.clone());
                                    }
                                    cx.notify();
                                }))
                                .into_any_element()
                            }
                            ContentDisplayRow::Match { index, depth } => {
                                let hit = matches.get(index)?.clone();
                                let position = format!("{}:{}", hit.hit.line, hit.hit.column);
                                let detail = format!(
                                    "{}:{} · {}\n{}",
                                    hit.hit.path.display(),
                                    position,
                                    hit.label(),
                                    hit.hit.snippet
                                );
                                let (snippet, match_range) = hit.hit.display_snippet();
                                let highlighted =
                                    gpui::StyledText::new(snippet).with_highlights([(
                                        match_range,
                                        gpui::HighlightStyle {
                                            background_color: Some(
                                                rgb(alera_gpui_desktop::visual_tokens::ACCENT)
                                                    .into(),
                                            ),
                                            color: Some(rgb(BG).into()),
                                            font_weight: Some(gpui::FontWeight::SEMIBOLD),
                                            ..Default::default()
                                        },
                                    )]);
                                let row_item = gpui_kit::component::list::ListItem::new((
                                    "content-search-result",
                                    index,
                                ))
                                .w_full()
                                .min_w_0()
                                .h(height)
                                .pl(px(11. + 14. * depth.min(12) as f32))
                                .pr_1()
                                .py_0()
                                .accessibility_label(detail.clone())
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(detail.clone())
                                        .build(window, cx)
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(position),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .child(highlighted),
                                        ),
                                )
                                .on_click(cx.listener({
                                    let hit = hit.clone();
                                    let snapshot = Arc::clone(&snapshot);
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        if this.workspace_generation == generation
                                            && Arc::ptr_eq(&this.content_matches, &snapshot)
                                        {
                                            this.open_content_search_hit_with_mode(
                                                &hit,
                                                Self::is_open_beside_modifier(&event.modifiers()),
                                                window,
                                                cx,
                                            );
                                        }
                                    }
                                }));
                                let menu_owner = cx.entity().downgrade();
                                let menu_snapshot = Arc::clone(&snapshot);
                                div()
                                    .id(("content-search-result-menu", index))
                                    .w_full()
                                    .child(row_item)
                                    .context_menu(move |menu, _, cx| {
                                        let locale = menu_owner
                                            .upgrade()
                                            .map(|entity| entity.read(cx).settings_menu_locale)
                                            .unwrap_or_else(|| UiLocale::from_preference("system"));
                                        let owner = menu_owner.clone();
                                        let hit = hit.clone();
                                        let snapshot = Arc::clone(&menu_snapshot);
                                        menu.item(
                                            gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                locale,
                                                "Open in Other Pane",
                                            ))
                                            .on_click(move |_, window, cx| {
                                                let _ = owner.update(cx, |this, cx| {
                                                    if this.workspace_generation == generation
                                                        && Arc::ptr_eq(
                                                            &this.content_matches,
                                                            &snapshot,
                                                        )
                                                    {
                                                        this.open_content_search_hit_with_mode(
                                                            &hit, true, window, cx,
                                                        );
                                                    }
                                                });
                                            }),
                                        )
                                    })
                                    .into_any_element()
                            }
                        })
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.content_results_scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    }

    fn content_search_input_snapshot(&self, cx: &App) -> (String, String, String) {
        (
            self.content_query
                .as_ref()
                .map(|input| input.read(cx).query().to_owned())
                .unwrap_or_default(),
            self.content_include_input.read(cx).query().to_owned(),
            self.content_exclude_input.read(cx).query().to_owned(),
        )
    }

    fn install_content_search_observers(&mut self, cx: &mut Context<Self>) {
        self.content_search_subscriptions.clear();
        self.content_input_snapshot = self.content_search_input_snapshot(cx);
        let Some(query) = self.content_query.clone() else {
            return;
        };
        let inputs = [
            query,
            self.content_include_input.clone(),
            self.content_exclude_input.clone(),
        ];
        for input in inputs {
            self.content_search_subscriptions
                .push(cx.observe(&input, |view, _, cx| {
                    view.schedule_content_search(cx);
                }));
        }
    }

    fn cancel_content_search_worker(&mut self) {
        if let Some(token) = self.content_search_cancel.take() {
            token.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn content_search_inputs_composing(&self, cx: &App) -> bool {
        self.content_query
            .as_ref()
            .is_some_and(|input| input.read(cx).composing())
            || self.content_include_input.read(cx).composing()
            || self.content_exclude_input.read(cx).composing()
    }

    fn content_search_has_path_filters(&self, cx: &App) -> bool {
        !self
            .content_include_input
            .read(cx)
            .query()
            .trim()
            .is_empty()
            || !self
                .content_exclude_input
                .read(cx)
                .query()
                .trim()
                .is_empty()
            || self.content_include_ignored
    }

    fn schedule_content_search(&mut self, cx: &mut Context<Self>) {
        if self.workspace_replace.is_some() || self.content_search_inputs_composing(cx) {
            return;
        }
        let snapshot = self.content_search_input_snapshot(cx);
        if snapshot == self.content_input_snapshot {
            return;
        }
        self.content_input_snapshot = snapshot;
        self.cancel_content_search_worker();
        self.content_request = self.content_request.wrapping_add(1);
        self.clear_content_search_matches();
        self.content_error = None;
        self.content_truncated = false;
        self.content_searched_query.clear();
        self.content_worktrees_searched = 0;
        self.content_worktrees_skipped = 0;
        let query_empty = self.content_input_snapshot.0.trim().is_empty();
        self.content_loading = !query_empty;
        cx.notify();
        if query_empty {
            return;
        }
        let ticket = self.content_request;
        let generation = self.workspace_generation;
        let delay = if self.content_search_options.regex {
            250
        } else {
            120
        };
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation == generation
                    && view.content_request == ticket
                    && view.workspace_replace.is_none()
                    && !view.content_search_inputs_composing(cx)
                {
                    view.search_project_contents(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn search_project_contents(&mut self, cx: &mut Context<Self>) {
        self.search_project_contents_inner(false, cx);
    }

    fn search_project_contents_inner(&mut self, retain: bool, cx: &mut Context<Self>) {
        if self.workspace_replace.is_some() {
            self.request_workspace_replace_preview(cx);
            return;
        }
        if self.content_search_inputs_composing(cx) {
            return;
        }
        self.content_input_snapshot = self.content_search_input_snapshot(cx);
        self.content_watch_pending = false;
        self.cancel_content_search_worker();
        let Some(query) = self
            .content_query
            .as_ref()
            .map(|input| input.read(cx).query().trim().to_owned())
        else {
            return;
        };
        self.content_request = self.content_request.wrapping_add(1);
        let ticket = self.content_request;
        let retain = retain && self.content_searched_query == query && !query.is_empty();
        if !retain {
            self.clear_content_search_matches();
            self.content_truncated = false;
            self.content_worktrees_searched = 0;
            self.content_worktrees_skipped = 0;
        }
        self.content_error = None;
        self.content_searched_query = query.clone();
        if query.is_empty() {
            self.content_loading = false;
            self.content_error = Some("Type text to search within workspace files".into());
            cx.notify();
            return;
        }
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        let scope = self.content_search_scope;
        let options = self.content_search_options;
        let filters = SearchPathFilters {
            include: self.content_input_snapshot.1.clone(),
            exclude: self.content_input_snapshot.2.clone(),
            include_ignored: self.content_include_ignored,
        };
        let cancellation = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.content_search_cancel = Some(cancellation.clone());
        self.content_loading = true;
        cx.spawn(async move |view, cx| {
            // Git worktree discovery, directory walking, decoding and content
            // matching all run off the GPUI UI thread. Results retain the
            // owning checkout so same-relative-path hits never get swapped.
            let result = cx
                .background_spawn(async move {
                    search_worktree_contents_with_filters(
                        &root,
                        &query,
                        scope,
                        options,
                        &filters,
                        &cancellation,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.content_request != ticket {
                    return;
                }
                view.content_loading = false;
                view.content_search_cancel = None;
                match result {
                    Ok(results) => {
                        view.content_matches = Arc::new(results.matches);
                        view.content_truncated = results.truncated;
                        view.content_worktrees_searched = results.searched_worktrees;
                        view.content_worktrees_skipped = results.skipped_worktrees;
                        view.content_error = None;
                    }
                    Err(error) => {
                        if !retain {
                            view.clear_content_search_matches();
                            view.content_truncated = false;
                        }
                        view.content_error = Some(format!("Content search failed: {error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_content_search_hit(
        &mut self,
        hit: &WorktreeContentMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_content_search_hit_with_mode(hit, false, window, cx);
    }

    fn open_content_search_hit_with_mode(
        &mut self,
        hit: &WorktreeContentMatch,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A UI event can arrive after a new search has replaced the results.
        // Never switch worktrees or open a stale result from an old snapshot.
        if !self.content_matches.iter().any(|item| item == hit) {
            self.model.set_status("Search result changed; rerun search");
            cx.notify();
            return;
        }
        if !beside {
            if let Ok(path) = hit.checked_path() {
                let source = native_external_editor_ui::CodeOpenSource::Search {
                    hit: hit.clone(),
                    ticket: self.content_request,
                    inputs: self.content_search_input_snapshot(cx),
                };
                if self.request_default_code_open(&path, source, false, window, cx) {
                    return;
                }
            }
        }
        self.open_checked_search_hit_with_mode(hit, beside, window, cx);
    }

    fn open_reference_hit(
        &mut self,
        hit: &WorktreeContentMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_reference_hit_with_mode(hit, false, window, cx);
    }

    fn open_reference_hit_with_mode(
        &mut self,
        hit: &WorktreeContentMatch,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.references_matches.iter().any(|item| item == hit) {
            self.model
                .set_status("Text references changed; run Find Text References again");
            cx.notify();
            return;
        }
        self.open_checked_search_hit_with_mode(hit, beside, window, cx);
    }

    /// Shared path validation, safe cross-worktree routing and Editor cursor
    /// navigation used by both the Search and Text References panels.
    fn open_checked_search_hit(
        &mut self,
        hit: &WorktreeContentMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_checked_search_hit_with_mode(hit, false, window, cx)
    }

    fn open_checked_search_hit_with_mode(
        &mut self,
        hit: &WorktreeContentMatch,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.cancel_implicit_code_open();
        let path = match hit.checked_path() {
            Ok(path) => path,
            Err(error) => {
                self.model.set_status(format!(
                    "Search result is unavailable: {error}; rerun search"
                ));
                cx.notify();
                return false;
            }
        };
        let owner = hit.root.clone();
        let line = hit.hit.line;
        let column = hit.hit.column;
        if worktree_hit_requires_switch(self.model.root(), hit) {
            // Keep the existing dirty-buffer, running Host and Git safety
            // gates. Do not fabricate a success if workspace switch refused.
            self.switch_workspace(owner.clone(), cx);
            if self.model.root() != owner {
                cx.notify();
                return false;
            }
        }
        if let Some(opened) = self.focus_detached_editor_path(&path, Some((line, column)), cx) {
            return opened;
        }
        if beside {
            if !self.open_file_beside(&path, window, cx) {
                return false;
            }
        } else if let Some((pane, instance)) = self.editor_instance_for_path(&path, cx) {
            if !self.focus_editor_instance(pane, instance, cx) {
                return false;
            }
            self.preview_editors.remove(&instance);
            self.release_primary_center_overlays(pane);
            self.explorer_preview_active = false;
        } else {
            if !self.model.open_path(&path) {
                self.model.set_status(
                    "Search result belongs to this worktree but could not be opened; rerun search",
                );
                cx.notify();
                return false;
            }
            self.open_editor(cx);
        }
        let Some(editor) = self.focused_editor().filter(|owner| {
            let editor = owner.read(cx);
            !editor.tabs_empty() && editor.document().path() == Some(path.as_path())
        }) else {
            self.model
                .set_status("Search result could not activate its exact Native Editor");
            cx.notify();
            return false;
        };
        let opened = match editor.update(cx, |editor, cx| {
            editor.navigate_to_content_hit_in_window(&path, line, column, window, cx)
        }) {
            Ok(()) => {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
                true
            }
            Err(error) => {
                self.model.set_status(format!(
                    "Cannot navigate to search result {line}:{column}: {error}; rerun search"
                ));
                false
            }
        };
        self.persist_session();
        cx.notify();
        opened
    }

    fn editor_dirty(&self, cx: &mut Context<Self>) -> bool {
        self.all_editor_owners()
            .any(|editor| editor.read(cx).has_unsaved_changes(cx))
    }

    fn draft_store(&self) -> Option<EditorDraftStore> {
        self.session_store
            .as_ref()
            .map(|store| EditorDraftStore::new(store.state_dir()))
    }

    /// Restore only this workspace's unsaved scratch buffers. Corrupt draft
    /// records remain untouched on error; no workspace file is ever written.
    fn restore_scratch_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.draft_store() else {
            return;
        };
        let mut tabs = EditorTabs::new(Some(store));
        match tabs.restore_scratch_drafts(self.model.root()) {
            Ok(0) => {}
            Ok(count) => {
                self.install_editor(tabs, cx);
                self.model.set_status(format!(
                    "Recovered {count} unsaved scratch tab(s) from local state; review before saving"
                ));
            }
            Err(error) => self.model.set_status(format!(
                "Scratch recovery blocked: {error}. Local recovery files were kept."
            )),
        }
    }

    fn refresh_shared_scratch_tabs(
        &mut self,
        window: gpui::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        if self.scratch_tabs_refresh_loading || self.session_store.is_none() {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let state_root = self
            .session_store
            .as_ref()
            .map(|store| store.state_dir().to_path_buf());
        let Some(state_root) = state_root else {
            return;
        };
        let root = self.model.root().to_path_buf();
        let workspace_generation = self.workspace_generation;
        self.scratch_tabs_refresh_loading = true;
        self.scratch_tabs_refresh_request = self.scratch_tabs_refresh_request.wrapping_add(1);
        let request = self.scratch_tabs_refresh_request;
        cx.spawn(async move |view, cx| {
            let root_for_refresh = root.clone();
            let result = cx
                .background_spawn(async move {
                    let workspaces = bridge.list_registered_workspaces()?;
                    let workspace_id =
                        select_registered_host_workspace(&root_for_refresh, &workspaces)?;
                    let store = EditorDraftStore::with_host(
                        &state_root,
                        bridge,
                        workspace_id,
                    );
                    if !store.shared_scratch_enabled() {
                        return Ok::<_, std::io::Error>(None);
                    }
                    let refreshed = store.restore_shared_scratch(&root_for_refresh)?;
                    Ok(Some((store, refreshed)))
                })
                .await;
            let _ = window.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| {
                    if view.scratch_tabs_refresh_request != request {
                        return;
                    }
                    view.scratch_tabs_refresh_loading = false;
                    if view.workspace_generation != workspace_generation {
                        return;
                    }
                    match result {
                        Ok(Some((store, refreshed))) => {
                            view.apply_shared_scratch_documents(
                                &root,
                                store,
                                refreshed,
                                window,
                                cx,
                            );
                        }
                        Ok(None) => {}
                        Err(error) => view.model.set_error_status(
                            alera_gpui_desktop::native_i18n::tr_message(
                                view.settings_menu_locale,
                                &format!(
                                    "Scratch tab refresh failed; local text is preserved: {error}"
                                ),
                            ),
                        ),
                    }
                })
            });
        })
        .detach();
    }

    fn apply_shared_scratch_documents(
        &mut self,
        root: &Path,
        store: EditorDraftStore,
        refreshed: alera_gpui_desktop::editor::SharedScratchRestore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let confirmed_local_writes = refreshed.confirmed_local_writes;
        let documents = refreshed.documents;
        let conflicts = refreshed.conflicts;
        let current_conflicts = conflicts
            .iter()
            .map(|id| (root.to_path_buf(), id.clone()))
            .collect::<HashSet<_>>();
        let newly_conflicted = conflicts
            .iter()
            .filter(|id| {
                !self
                    .notified_shared_scratch_conflicts
                    .contains(&(root.to_path_buf(), (*id).clone()))
            })
            .cloned()
            .collect::<Vec<_>>();
        self.notified_shared_scratch_conflicts = current_conflicts;
        if !newly_conflicted.is_empty() {
            let titles = newly_conflicted
                .iter()
                .map(|id| {
                    documents
                        .iter()
                        .find(|document| document.scratch_id() == Some(id.as_str()))
                        .and_then(|document| document.scratch_title())
                        .unwrap_or("Untitled")
                })
                .collect::<Vec<_>>()
                .join(", ");
            let message = alera_gpui_desktop::native_i18n::tr_message(
                self.settings_menu_locale,
                &format!(
                    "Scratch conflict in {titles}. Your local text is in the affected tabs and their recovery drafts; the Host version is on the Host."
                ),
            );
            self.toasts.update(cx, |host, cx| {
                host.push_scratch_conflict(&message, cx);
            });
        }
        if !conflicts.is_empty() {
            cx.notify();
        }
        if self.editor.is_none() && self.secondary_editor.is_none() {
            if documents.is_empty() {
                return;
            }
            let mut tabs = EditorTabs::new(Some(store));
            match tabs.reconcile_shared_scratch_documents(
                root,
                documents,
                &confirmed_local_writes,
                &conflicts,
            ) {
                Ok(_) => self.install_editor(tabs, cx),
                Err(error) => self.model.set_error_status(
                    alera_gpui_desktop::native_i18n::tr_message(
                        self.settings_menu_locale,
                        &format!("Scratch tab refresh failed; local text is preserved: {error}"),
                    ),
                ),
            }
            return;
        }

        let secondary_ids: std::collections::HashSet<String> = self.secondary_editor.as_ref().map_or_else(
            Default::default,
            |editor| {
                editor
                    .read(cx)
                    .scratch_tab_instances()
                    .into_iter()
                    .map(|(_, id)| id)
                    .collect::<std::collections::HashSet<_>>()
            },
        );
        let mut primary_documents = Vec::new();
        let mut secondary_documents = Vec::new();
        for document in documents {
            let Some(id) = document.scratch_id().map(ToOwned::to_owned) else {
                continue;
            };
            if self.editor.is_none() || secondary_ids.contains(&id) {
                secondary_documents.push(document);
            } else {
                primary_documents.push(document);
            }
        }
        if let Some(editor) = self.editor.clone() {
            if let Err(error) = editor.update(cx, |editor, cx| {
                editor.reconcile_shared_scratch_documents(
                    root,
                    primary_documents,
                    &confirmed_local_writes,
                    &conflicts,
                    store.clone(),
                    window,
                    cx,
                )
            }) {
                self.model.set_error_status(alera_gpui_desktop::native_i18n::tr_message(
                    self.settings_menu_locale,
                    &format!("Scratch tab refresh failed; local text is preserved: {error}"),
                ));
            }
        }
        if let Some(editor) = self.secondary_editor.clone() {
            if let Err(error) = editor.update(cx, |editor, cx| {
                editor.reconcile_shared_scratch_documents(
                    root,
                    secondary_documents,
                    &confirmed_local_writes,
                    &conflicts,
                    store,
                    window,
                    cx,
                )
            }) {
                self.model.set_error_status(alera_gpui_desktop::native_i18n::tr_message(
                    self.settings_menu_locale,
                    &format!("Scratch tab refresh failed; local text is preserved: {error}"),
                ));
            }
        }
    }

    fn open_editor(&mut self, cx: &mut Context<Self>) {
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.git_original_active = false;
        self.git_graph_center_open = false;
        let Some(path) = self.model.selected_path().map(PathBuf::from) else {
            self.model.set_status("Choose a text file before editing");
            cx.notify();
            return;
        };
        self.explorer_preview_active = false;
        let root = self.model.root().to_path_buf();
        if self.focus_detached_editor_path(&path, None, cx).is_some() {
            self.model.release_path(&path);
            return;
        }
        // Never open the same disk file as two independent mutable buffers.
        // If a pane already owns it, focus that exact existing document.
        if self.focus_existing_main_editor_path(&path, cx).is_some() {
            return;
        }
        if self.editor.is_none() {
            let mut tabs = EditorTabs::new(self.draft_store());
            match tabs.open_file_at_start(&root, &path) {
                Ok(effect) => {
                    self.model.set_status(effect.status());
                    self.install_editor(tabs, cx);
                    self.model.release_path(&path);
                    self.center_view = CenterView::Editor;
                    self.release_primary_center_overlays(PaneSlot::Primary);
                }
                Err(error) => self.model.set_status(format!(
                    "Cannot edit {}: {error}. Recovery draft kept for investigation when one exists.",
                    path.display()
                )),
            }
            self.sync_mixed_tabs(cx);
            self.save_mixed_pane_layout(cx);
            cx.notify();
            return;
        }
        let owner = self.focused_editor().expect("primary editor installed");
        let result = owner.update(cx, |editor, cx| editor.open_in_place(&root, &path, cx));
        match result {
            Ok(effect) => {
                self.model.set_status(effect.status());
                self.model.release_path(&path);
                self.center_view = CenterView::Editor;
                self.release_primary_center_overlays(self.mixed_panes.focused_pane());
            }
            Err(error) => self.model.set_status(format!(
                "Cannot edit {}: {error}. Recovery draft kept for investigation when one exists.",
                path.display()
            )),
        }
        self.sync_mixed_tabs(cx);
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    fn save_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.focused_editor() else {
            return;
        };
        if editor.read(cx).tabs_empty() {
            self.model.set_status("Open or create a file before saving");
            cx.notify();
            return;
        }
        let path = editor.read(cx).document().path().map(PathBuf::from);
        if path.is_none() {
            // Align with Flutter: saving Untitled opens Save As instead of
            // refusing with "Scratch document requires Save As".
            editor.update(cx, |editor, cx| editor.prompt_save_as(cx));
            self.model
                .set_status("Choose a workspace path to save the untitled file");
            cx.notify();
            return;
        }
        let saved = editor.update(cx, |editor, cx| editor.save(cx));
        if saved {
            if self.model.selected_path() == path.as_deref() {
                self.model.reload_active();
            }
        }
        let status = editor.read(cx).status_text().to_owned();
        self.model.set_status(status);
        cx.notify();
    }

    fn save_all_editors(&mut self, cx: &mut Context<Self>) {
        let mut report = SaveAllReport::default();
        let mut first_untitled = None;
        // Each split pane owns distinct live editor documents. Never switch
        // tabs merely to save file-backed buffers in an inactive pane.
        for editor in self.all_editor_owners() {
            let pane_report = editor.update(cx, |editor, cx| editor.save_all(cx));
            if pane_report.needs_save_as > 0 && first_untitled.is_none() {
                first_untitled = Some(editor);
            }
            report.merge(pane_report);
        }
        if report.saved > 0 {
            self.model.reload_active();
        }
        let status = if first_untitled.is_some() {
            format!(
                "{}; opening Save As for first untitled file",
                report.status()
            )
        } else {
            report.status()
        };
        self.model.set_status(status);
        if let Some(editor) = first_untitled {
            editor.update(cx, |editor, cx| {
                editor.prompt_first_dirty_untitled_save_as(cx);
            });
            self.center_view = CenterView::Editor;
        }
        cx.notify();
    }

    fn new_editor_in_pane(&mut self, pane: PaneSlot, cx: &mut Context<Self>) {
        if pane == PaneSlot::Secondary && !self.mixed_panes.has_secondary() {
            self.model
                .set_status("Split a tab before creating a file in the second pane");
            cx.notify();
            return;
        }
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.explorer_preview_active = false;
        let root = self.model.root().to_path_buf();
        let mut opened = false;
        if self.editor_for_pane(pane).is_none() {
            let mut tabs = EditorTabs::new(self.draft_store());
            match tabs.open_scratch(&root) {
                Ok(effect) => {
                    self.model.set_status(effect.status());
                    match pane {
                        PaneSlot::Primary => self.install_editor(tabs, cx),
                        PaneSlot::Secondary => self.install_secondary_editor(tabs, cx),
                    }
                    self.center_view = CenterView::Editor;
                    opened = true;
                }
                Err(error) => self
                    .model
                    .set_status(format!("Cannot create an editor: {error}")),
            }
        } else if let Some(owner) = self.editor_for_pane(pane) {
            let result = owner.update(cx, |editor, cx| editor.open_scratch(&root, cx));
            match result {
                Ok(effect) => {
                    self.model.set_status(effect.status());
                    self.center_view = CenterView::Editor;
                    opened = true;
                }
                Err(error) => self
                    .model
                    .set_status(format!("Cannot create an editor: {error}")),
            }
        }
        if opened {
            self.release_primary_center_overlays(pane);
        }
        self.mixed_panes.focus_pane(pane);
        self.sync_mixed_tabs(cx);
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    fn new_editor(&mut self, cx: &mut Context<Self>) {
        self.new_editor_in_pane(self.mixed_panes.focused_pane(), cx);
    }

    fn persist_preview_selection_change(&mut self, closed: bool, cx: &mut Context<Self>) {
        self.persist_session();
        if !self.mixed_panes.has_secondary() {
            return;
        }
        if closed
            && self.model.tabs().is_empty()
            && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
            && self.split_input_handoff_ready(cx)
        {
            // With its last visible document closed, Primary no longer has
            // any content. Bring the existing sibling home without closing it.
            self.unsplit_mixed_panes(cx);
            self.refresh_terminal_split_output(cx);
        } else {
            self.save_mixed_pane_layout(cx);
        }
    }

    fn persist_session(&mut self) {
        if self.startup_preview_restore_pending {
            return;
        }
        if let Some(store) = &self.session_store {
            if let Err(error) = store.save(&self.model) {
                eprintln!("Alera GPUI: unable to persist preview session: {error}");
                self.model
                    .set_status(format!("Preview state not saved: {error}"));
            } else if let Ok(recent) = store.recent_workspaces() {
                self.recent_workspaces = recent;
            }
        }
    }

    fn pin_current_project(&mut self, cx: &mut Context<Self>) {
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

    fn unpin_project(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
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

    fn refresh_worktrees(&mut self, cx: &mut Context<Self>) {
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

    fn toggle_worktree_creator(&mut self, cx: &mut Context<Self>) {
        if self.worktree_create_input.is_some() {
            self.worktree_create_input = None;
            self.worktree_create_root = None;
            self.worktree_create_from_existing = false;
        } else {
            self.begin_worktree_for_project(self.model.root().to_path_buf(), cx);
        }
        cx.notify();
    }

    fn begin_worktree_for_project(&mut self, root: PathBuf, cx: &mut Context<Self>) {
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
        self.worktree_create_root = Some(project_root);
        self.worktree_create_from_existing = false;
        self.worktree_error = None;
        self.worktree_create_input =
            Some(cx.new(|cx| QuickOpenInput::with_placeholder("feature/new-branch", cx)));
        self.show_project_management = true;
        cx.notify();
    }

    fn create_worktree(&mut self, cx: &mut Context<Self>) {
        self.submit_worktree_creation(None, cx);
    }

    fn create_worktree_in_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            WorkspaceBranch::New
        };
        self.create_workspace_for_branch(root, branch, source, dialog, cx);
    }

    fn switch_workspace(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.switch_workspace_with_history(root, None, true, cx);
    }

    /// Existing-workspace MCP navigation must not create an initial PTY.
    /// Keep manual selection and new Workspace creation unchanged.
    fn switch_workspace_without_terminal(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.switch_workspace_with_history(root, None, false, cx);
    }

    fn navigate_sidebar_history(&mut self, forward: bool, cx: &mut Context<Self>) {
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
        if self.workspace_replace_applying() {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Finish or stop replacements before switching workspaces",
            ));
            cx.notify();
            return;
        }
        if self.has_live_composer_drafts(cx)
            && dunce::canonicalize(&root).is_ok_and(|path| path != self.model.root())
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Send or clear terminal composer drafts before switching workspaces",
            ));
            cx.notify();
            return;
        }
        // Detached Editors retain their workspace's live draft owner.
        if self.detached_editor_window.is_some()
            && dunce::canonicalize(&root).is_ok_and(|path| path != self.model.root())
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Return the detached editor before switching workspaces",
            ));
            cx.notify();
            return;
        }
        // A single shared TerminalDock belongs to this workspace. Return
        // its detached window before replacing the workspace generation.
        if self.detached_host_window.is_some()
            && dunce::canonicalize(&root).is_ok_and(|path| path != self.model.root())
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Return the detached terminal before switching workspaces",
            ));
            cx.notify();
            return;
        }
        if self.detached_web_preview_window.is_some()
            && dunce::canonicalize(&root).is_ok_and(|path| path != self.model.root())
        {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Return the detached web preview before switching workspaces",
            ));
            cx.notify();
            return;
        }
        if self.worktree_busy
            || self.mcp_workspace_create_busy
            || self.terminal_create_flow.is_creating()
            || self.git_action_busy
            || self.agent_launch_busy
            || self.mcp_compare_busy
        {
            self.model.set_status(
                "Finish current Git, Worktree or Host terminal create before switching projects",
            );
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
        history.push_back(previous);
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

    fn pick_workspace(&mut self, cx: &mut Context<Self>) {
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

    /// Register a separately identified Native window with an already
    /// running Host. Classic remains registered as its own App window.
    fn connect_mcp_ui_bridge(&mut self, cx: &mut Context<Self>) {
        if self.mcp_ui_bridge.is_some() {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.as_ref() else {
            self.mcp_ui_status = "MCP: existing Alera CLI unavailable".into();
            cx.notify();
            return;
        };
        match bridge.start_native_mcp_ui(self.mcp_ui_window_id.clone()) {
            Ok(connection) => {
                self.mcp_ui_bridge = Some(connection);
                self.mcp_ui_status = "MCP: registering Native window…".into();
                self.mcp_ui_ready = false;
                self.refresh_mcp_host_workspaces(cx);
            }
            Err(error) => {
                self.mcp_ui_ready = false;
                self.mcp_ui_status = format!("MCP: {error}");
            }
        }
        cx.notify();
    }

    fn refresh_mcp_host_workspaces(&mut self, cx: &mut Context<Self>) {
        if self.mcp_host_workspaces_loading {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        self.mcp_host_workspaces_loading = true;
        self.mcp_host_workspaces_request = self.mcp_host_workspaces_request.wrapping_add(1);
        let request = self.mcp_host_workspaces_request;
        let generation = self.workspace_generation;
        let store = self.session_store.clone();
        let known_orders = self.sidebar_tab_orders.known_ids();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.list_registered_workspaces().map(|workspaces| {
                        let orders = store.map(|store| {
                            native_sidebar_tab_order_ui::load_saved_tab_orders(
                                &store,
                                &workspaces,
                                &known_orders,
                            )
                        });
                        (workspaces, orders.unwrap_or_default())
                    })
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.mcp_host_workspaces_request != request
                {
                    return;
                }
                view.mcp_host_workspaces_loading = false;
                match result {
                    Ok((workspaces, orders)) => {
                        view.sidebar_tab_orders.add_saved(orders);
                        view.mcp_host_workspaces = workspaces;
                        view.reconcile_current_workspace_sessions(cx);
                    }
                    Err(_) => view.mcp_host_workspaces.clear(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn sidebar_layout_snapshot(&self) -> NativeSidebarLayout {
        NativeSidebarLayout {
            projects_collapsed: self.projects_sidebar_collapsed,
            context_visible: self.right_sidebar_visible,
            projects_width: self.projects_sidebar_width,
            context_width: self.right_sidebar_width,
            context_is_git: self.right_sidebar_view == RightSidebarView::Git,
            context_is_search: self.right_sidebar_view == RightSidebarView::Search,
            context_is_references: self.right_sidebar_view == RightSidebarView::References,
            context_is_pull_requests: self.right_sidebar_view == RightSidebarView::PullRequests,
            context_is_agent_context: self.right_sidebar_view == RightSidebarView::AgentContext,
            agents_as_list: self.sidebar_view_options.agents_as_list,
            git_changes_flat: self.git_sidebar_options.view == GitSidebarViewMode::Flat,
            git_changes_unified: self.git_sidebar_options.grouping == GitSidebarGroupMode::Unified,
            quick_open_include_ignored: self.quick_open_include_ignored,
        }
    }

    /// Persist on final drag or click, never on every mouse-move frame.
    /// While a write is in flight, the latest UI state is coalesced and
    /// saved after that write returns. All unrelated settings stay intact.
    fn save_sidebar_layout(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_save_busy {
            return;
        }
        let next = self.sidebar_layout_snapshot();
        let expected = self.native_settings.sidebar_layout.clone();
        if next == expected {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            self.model
                .set_status("Native sidebar state cannot be persisted: no settings store");
            return;
        };
        self.sidebar_save_busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                store.compare_and_set_sidebar_layout(&expected, &next)
            }).await;
            view.update(cx, |view, cx| {
                view.sidebar_save_busy = false;
                match result {
                    Ok(settings) => {
                        view.native_settings.sidebar_layout = settings.sidebar_layout;
                        // A newer click/drag may have arrived during the write.
                        if view.sidebar_layout_snapshot() != view.native_settings.sidebar_layout {
                            view.save_sidebar_layout(cx);
                        }
                    }
                    Err(error) => view.model.set_status(format!(
                        "Native sidebar settings not saved: {error}; restart to reload another window's state"
                    )),
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    fn install_native_settings(&mut self, settings: NativeSettings, cx: &mut Context<Self>) {
        if self.sidebar_resize_drag.is_none() && !self.sidebar_save_busy {
            self.projects_sidebar_collapsed = settings.sidebar_layout.projects_collapsed;
            self.projects_sidebar_width = settings.sidebar_layout.projects_width;
            self.sidebar_view_options.agents_as_list = settings.sidebar_layout.agents_as_list;
            self.git_sidebar_options.view = if settings.sidebar_layout.git_changes_flat {
                GitSidebarViewMode::Flat
            } else {
                GitSidebarViewMode::Tree
            };
            self.git_sidebar_options.grouping = if settings.sidebar_layout.git_changes_unified {
                GitSidebarGroupMode::Unified
            } else {
                GitSidebarGroupMode::ByArea
            };
            self.quick_open_include_ignored = settings.sidebar_layout.quick_open_include_ignored;
            self.right_sidebar_visible = settings.sidebar_layout.context_visible;
            self.right_sidebar_width = settings.sidebar_layout.context_width;
            self.right_sidebar_view = if settings.sidebar_layout.context_is_agent_context {
                RightSidebarView::AgentContext
            } else if settings.sidebar_layout.context_is_pull_requests {
                RightSidebarView::PullRequests
            } else if settings.sidebar_layout.context_is_references {
                RightSidebarView::References
            } else if settings.sidebar_layout.context_is_search {
                RightSidebarView::Search
            } else if settings.sidebar_layout.context_is_git {
                RightSidebarView::Git
            } else {
                RightSidebarView::Explorer
            };
        }
        let visibility = ExplorerVisibilityOptions {
            show_hidden: settings.explorer_show_hidden,
            show_ignored: settings.explorer_show_ignored,
        };
        if self.explorer_visibility != visibility {
            if let Some(tree) = &mut self.tree {
                if let Err(error) = tree.set_visibility_options(visibility) {
                    self.native_settings_error = Some(format!(
                        "Explorer could not apply Rust Host preferences: {error}"
                    ));
                    cx.notify();
                    return;
                }
            }
            self.explorer_visibility = visibility;
            self.explorer_multi_selection.clear();
            self.explorer_selection = None;
            self.explorer_context_menu = None;
            self.file_index = None;
            self.file_index_loading = false;
            self.file_index_request = self.file_index_request.wrapping_add(1);
            if !self
                .explorer_filter_input
                .read(cx)
                .query()
                .trim()
                .is_empty()
            {
                self.ensure_file_index(cx);
            }
            if self.quick_open.is_some() {
                self.ensure_quick_open_index(cx);
            }
        }
        if self.native_settings.auto_git_fetch_enabled != settings.auto_git_fetch_enabled
            || self.native_settings.auto_git_fetch_interval_minutes
                != settings.auto_git_fetch_interval_minutes
        {
            self.last_auto_git_fetch = Instant::now();
        }
        let tab_size = settings.editor_tab_size;
        self.terminals
            .set_scrollback_lines(settings.terminal_scrollback_lines as usize);
        self.native_settings = settings;
        self.native_settings_error = None;
        for editor in self.all_editor_owners() {
            editor.update(cx, |editor, cx| editor.set_tab_size(tab_size, cx));
        }
        cx.notify();
    }

    /// The Host authenticates the Agent and allowlists the path. Native
    /// independently rechecks its live Workspace registration and store,
    /// and acknowledges shared scalar settings only after Rust Host readback.
    /// Shared settings have one owner: Rust Runtime Host. The historical
    /// Native JSON store is migration-only and must never answer MCP get or
    /// update requests, including read-only safety and extended preferences.
    fn apply_native_mcp_setting(&mut self, command: &NativeMcpUiCommand, cx: &mut Context<Self>) {
        self.apply_shared_mcp_setting(command.clone(), cx);
    }

    fn change_native_setting(
        &mut self,
        path: &str,
        value: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        self.change_shared_desktop_setting(path, value, cx);
    }

    /// Host has already authorized the target and parameters, but this window
    /// must independently confirm the target exists in its visible Workbench.
    /// Only implemented operations can produce a successful acknowledgment.
    fn apply_native_mcp_action(
        &mut self,
        command: &NativeMcpUiCommand,
        cx: &mut Context<Self>,
    ) -> Result<Option<String>, &'static str> {
        let target = self
            .mcp_host_workspaces
            .iter()
            .find(|workspace| workspace.id == command.workspace_id)
            .ok_or("workspace_missing")?;
        let target_path = dunce::canonicalize(&target.path).map_err(|_| "workspace_missing")?;
        if !target_path.is_dir() {
            return Err("workspace_missing");
        }

        if target_path != self.model.root() && command.action != "open_settings" {
            if !matches!(
                command.action.as_str(),
                "focus_workspace" | "open_file" | "reveal_file" | "select_tab" | "focus_agent"
            ) {
                return Err("not_visible");
            }
            self.switch_workspace_without_terminal(target_path.clone(), cx);
            if self.model.root() != target_path {
                return Err("not_visible");
            }
        }

        let args = command.arguments.as_object().ok_or("ui_not_ready")?;
        match command.action.as_str() {
            "open_settings" => {
                let section = args
                    .get("sectionId")
                    .and_then(|value| value.as_str())
                    .unwrap_or("application");
                self.show_native_settings_section(section, cx)?;
                self.model
                    .set_status(format!("Native Settings · {section}"));
                cx.notify();
                if self.settings_section.as_deref() == Some(section) {
                    Ok(None)
                } else {
                    Err("not_visible")
                }
            }
            "focus_workspace" => {
                if self.model.root() != target_path {
                    return Err("not_visible");
                }
                cx.notify();
                Ok(None)
            }
            "reveal_file" | "open_file" => {
                let relative = args
                    .get("relativePath")
                    .and_then(|path| path.as_str())
                    .ok_or("invalid_path")?;
                let relative_path = Path::new(relative);
                if !Self::valid_editor_layout_key(relative_path) || relative.len() > 1024 {
                    return Err("invalid_path");
                }
                let target_file = dunce::canonicalize(self.model.root().join(relative_path))
                    .map_err(|_| "file_missing")?;
                if !target_file.starts_with(self.model.root()) || !target_file.is_file() {
                    return Err("invalid_path");
                }
                if command.action == "reveal_file" {
                    let Some(tree) = self.tree.as_mut() else {
                        return Err("ui_not_ready");
                    };
                    if !tree.reveal(relative_path).map_err(|_| "not_visible")? {
                        return Err("not_visible");
                    }
                    self.tree_mode = true;
                    self.explorer_selection = Some(target_file);
                    cx.notify();
                    return Ok(None);
                }
                // Reuse the Host's already-authorized external-editor choice,
                // but independently enforce the workspace boundary and line/
                // column arguments before acknowledging a process spawn.
                let mode = args
                    .get("openMode")
                    .and_then(|value| value.as_str())
                    .unwrap_or("reuse");
                let editor_choice = args
                    .get("editor")
                    .and_then(|value| value.as_str())
                    .unwrap_or("alera");
                let line = args
                    .get("line")
                    .map(|value| value.as_u64().ok_or("invalid_path"))
                    .transpose()?;
                let column = args
                    .get("column")
                    .map(|value| value.as_u64().ok_or("invalid_path"))
                    .transpose()?;
                if column.is_some() && line.is_none() {
                    return Err("invalid_path");
                }
                if !matches!(mode, "reuse" | "new") || (editor_choice != "alera" && mode != "reuse")
                {
                    return Err("ui_not_ready");
                }
                if matches!(editor_choice, "zed" | "vscode") {
                    match alera_gpui_desktop::git_external_open::launch_mcp_external_editor(
                        self.model.root(),
                        relative_path,
                        editor_choice,
                        line,
                        column,
                    ) {
                        Ok(()) => {
                            self.model.set_status(format!(
                                "MCP: opened {} in {}",
                                relative_path.display(),
                                if editor_choice == "zed" {
                                    "Zed"
                                } else {
                                    "VS Code"
                                },
                            ));
                            cx.notify();
                            return Ok(None);
                        }
                        Err(error) => {
                            self.model
                                .set_status(format!("MCP external editor unavailable: {error}"));
                            cx.notify();
                            return Err("ui_not_ready");
                        }
                    }
                }
                if editor_choice != "alera" {
                    return Err("ui_not_ready");
                }
                let already_open = self.editor_instance_for_path(&target_file, cx).is_some()
                    || self.detached_editor_for_path(&target_file, cx).is_some();
                // "new" is a real new file-backed Tab when this path has no
                // editor. Reopening an already-editable path as another
                // mutable buffer is not safe in Native's two-pane document
                // ownership model; reject rather than fake a new Tab.
                let requires_new = match native_mcp_file_open_requires_new(mode, already_open) {
                    Ok(create) => create,
                    Err(code) => {
                        if mode == "new" && already_open {
                            self.model.set_status(
                                "This file already has a writable Editor tab. Native cannot create a second independent writable buffer; use openMode=reuse.",
                            );
                            cx.notify();
                        }
                        return Err(code);
                    }
                };
                let location = if let Some(line) = line {
                    let line: usize = line.try_into().map_err(|_| "invalid_path")?;
                    let column: usize =
                        column.unwrap_or(1).try_into().map_err(|_| "invalid_path")?;
                    if line == 0 || column == 0 {
                        return Err("invalid_path");
                    }
                    Some((line, column))
                } else {
                    None
                };
                if let Some(focused) = self.focus_detached_editor_path(&target_file, location, cx) {
                    return if focused {
                        Ok(None)
                    } else {
                        Err("not_visible")
                    };
                }
                self.open_main_working_editor_path(&target_file, cx)?;
                let Some(editor) = self.focused_editor() else {
                    return Err("ui_not_ready");
                };
                if editor.read(cx).document().path() != Some(target_file.as_path())
                    || self.center_view != CenterView::Editor
                    || (requires_new && self.editor_instance_for_path(&target_file, cx).is_none())
                {
                    return Err("not_visible");
                }
                if let Some(line) = line {
                    let line: usize = line.try_into().map_err(|_| "invalid_path")?;
                    let column: usize =
                        column.unwrap_or(1).try_into().map_err(|_| "invalid_path")?;
                    if line == 0 || column == 0 {
                        return Err("invalid_path");
                    }
                    editor
                        .update(cx, |editor, cx| {
                            editor.navigate_to_content_hit(&target_file, line, column, cx)
                        })
                        .map_err(|_| "not_visible")?;
                }
                cx.notify();
                Ok(None)
            }
            "select_tab" | "focus_agent" => {
                let tab_id = args
                    .get("tabId")
                    .and_then(|id| id.as_str())
                    .ok_or("tab_missing")?;
                if self.terminals.session_list_is_stale() {
                    return Err("tab_missing");
                }
                let handle = matching_host_tab_handle(command, &self.terminals.sessions)
                    .ok_or("tab_missing")?
                    .to_owned();
                self.select_terminal(handle.clone(), cx);
                let active = self
                    .terminals
                    .active_tab
                    .and_then(|index| self.terminals.tabs.get(index))
                    .is_some_and(|tab| tab.handle == handle);
                if !active {
                    return Err("not_visible");
                }
                Ok(Some(tab_id.to_owned()))
            }
            // Background Git Graph selection, compare and creation paths all
            // have dedicated request-ticket owners and deferred receipts.
            _ => Err("ui_not_ready"),
        }
    }

    fn start_native_mcp_git_graph(&mut self, command: NativeMcpUiCommand, cx: &mut Context<Self>) {
        let registered = self.mcp_host_workspaces.iter().any(|workspace| {
            workspace.id == command.workspace_id
                && dunce::canonicalize(&workspace.path).ok().as_deref() == Some(self.model.root())
        });
        let args = command.arguments.as_object();
        let supported = args.is_some_and(|args| {
            args.keys().all(|key| {
                matches!(
                    key.as_str(),
                    "allBranches" | "favoritesOnly" | "selectedRef" | "filePath" | "gitDiffRoot"
                )
            }) && ["allBranches", "favoritesOnly"]
                .into_iter()
                .all(|key| args.get(key).is_none_or(serde_json::Value::is_boolean))
                && args.get("selectedRef").is_none_or(|value| {
                    value.as_str().is_some_and(|name| {
                        !name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
                    })
                })
                && ["filePath", "gitDiffRoot"].into_iter().all(|key| {
                    args.get(key).is_none_or(|value| {
                        value.as_str().is_some_and(|path| {
                            !path.is_empty()
                                && path.len() <= 1024
                                && !path.chars().any(char::is_control)
                        })
                    })
                })
        });
        if !registered || !supported {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(
                    &command.request_id,
                    false,
                    None,
                    Some(if !registered {
                        "workspace_missing"
                    } else {
                        "ui_not_ready"
                    }),
                );
            }
            return;
        }
        if self.mixed_panes.active_in(self.mixed_panes.focused_pane())
            != Some(&WorkbenchTabIdentity::GitHistory)
            && !self.allow_terminal_handoff(cx)
        {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(&command.request_id, false, None, Some("not_visible"));
            }
            return;
        }
        let args = command
            .arguments
            .as_object()
            .expect("validated graph arguments");
        self.git_history_options.all_branches = args
            .get("allBranches")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(self.git_history_options.all_branches);
        self.git_history_options.favorites_only = args
            .get("favoritesOnly")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(self.git_history_options.favorites_only);
        if self.git_history_options.favorites_only {
            self.git_history_options.all_branches = true;
        }
        self.git_history_options.selected_ref = args
            .get("selectedRef")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.git_history_options.file_path = args
            .get("filePath")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.git_history_options.git_diff_root = args
            .get("gitDiffRoot")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.activate_center_git_graph_tab(cx);
        self.load_git_history(Some(command), cx);
    }

    /// Use the existing Host-owned managed Workspace workflow. Only one
    /// request at a time, and no success receipt until both the Host's new
    /// registered Workspace and this actual Native Workbench selection agree.
    fn start_native_mcp_workspace_create(
        &mut self,
        command: NativeMcpUiCommand,
        cx: &mut Context<Self>,
    ) {
        let valid_caller = self
            .mcp_host_workspaces
            .iter()
            .find(|entry| entry.id == command.workspace_id)
            .and_then(|entry| dunce::canonicalize(&entry.path).ok())
            .as_deref()
            == Some(self.model.root());
        let request = HostManagedWorkspaceRequest::from_host_arguments(&command.arguments);
        let busy = self.mcp_workspace_create_busy
            || self.mcp_compare_busy
            || self.worktree_busy
            || self.git_action_busy
            || self.agent_launch_busy
            || self.terminal_create_flow.is_creating();
        let Some(bridge) = self.runtime_bridge.clone() else {
            if let Some(mcp) = self.mcp_ui_bridge.as_mut() {
                let _ = mcp.complete(&command.request_id, false, None, Some("ui_not_ready"));
            }
            return;
        };
        if !valid_caller || request.is_err() || busy {
            if let Some(mcp) = self.mcp_ui_bridge.as_mut() {
                let code = if !valid_caller {
                    "workspace_missing"
                } else if busy {
                    "ui_not_ready"
                } else {
                    "workspace_create_failed"
                };
                let _ = mcp.complete(&command.request_id, false, None, Some(code));
            }
            return;
        }
        let request = request.expect("Host Workspace args checked");
        self.mcp_workspace_create_busy = true;
        self.mcp_workspace_create_request = self.mcp_workspace_create_request.wrapping_add(1);
        let ticket = self.mcp_workspace_create_request;
        let generation = self.workspace_generation;
        self.model
            .set_status("Creating Host-managed Workspace for MCP Agent…");
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { bridge.create_mcp_workspace(&request) }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.mcp_workspace_create_request != ticket {
                    return;
                }
                view.mcp_workspace_create_busy = false;
                match result {
                    Ok(created) => {
                        // The switch can still be refused, so never report
                        // success from the creation alone.
                        view.switch_workspace(created.path.clone(), cx);
                        let visible = view.model.root() == created.path;
                        if visible {
                            if let Some(mcp) = view.mcp_ui_bridge.as_mut() {
                                if mcp.complete_workspace(&command.request_id, &created.id).is_err() {
                                    view.model.set_status("Created Workspace is open but MCP Host completion failed; inspect Host state before retrying");
                                } else {
                                    view.model.set_status("Host-managed MCP Workspace created and selected");
                                }
                            }
                        } else {
                            view.model.set_status("Host created the Workspace, but Native did not switch. Reopen it from Projects; do not create a duplicate");
                            if let Some(mcp) = view.mcp_ui_bridge.as_mut() {
                                let _ = mcp.complete(&command.request_id, false, None, Some("not_visible"));
                            }
                        }
                    }
                    Err(error) => {
                        view.model.set_status(format!("MCP Workspace creation not confirmed: {error}; check Host workspaces before retrying"));
                        if let Some(mcp) = view.mcp_ui_bridge.as_mut() {
                            let _ = mcp.complete(&command.request_id, false, None, Some("workspace_create_failed"));
                        }
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// A deferred Host UI receipt. The comparison must be computed on a
    /// worker and actually installed in the visible Git pane before success.
    fn start_native_mcp_compare(&mut self, command: NativeMcpUiCommand, cx: &mut Context<Self>) {
        let authorized_root = self
            .mcp_host_workspaces
            .iter()
            .find(|entry| entry.id == command.workspace_id)
            .and_then(|entry| dunce::canonicalize(&entry.path).ok());
        let valid_workspace = authorized_root.as_deref() == Some(self.model.root());
        let arguments = command.arguments.as_object();
        let refs = arguments.and_then(|args| {
            Some((
                args.get("baseRef")?.as_str()?.to_owned(),
                args.get("headRef")?.as_str()?.to_owned(),
                args.get("gitDiffRoot")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned),
            ))
        });
        if !valid_workspace || refs.is_none() || self.mcp_compare_busy || self.git_diff_loading {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(
                    &command.request_id,
                    false,
                    None,
                    Some(if !valid_workspace {
                        "workspace_missing"
                    } else {
                        "ui_not_ready"
                    }),
                );
            }
            return;
        }
        let (base, head, scope) = refs.expect("refs checked");
        if !self.start_branch_range_tab(base, head, scope, Some(command.clone()), cx) {
            if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
                let _ = bridge.complete(&command.request_id, false, None, Some("not_visible"));
            }
        }
    }

    fn finish_native_mcp_action(
        &mut self,
        command: &NativeMcpUiCommand,
        result: Result<Option<String>, &'static str>,
    ) {
        let (applied, tab_id, error) = match result {
            Ok(tab_id) => (true, tab_id, None),
            Err(code) => (false, None, Some(code)),
        };
        if let Some(bridge) = self.mcp_ui_bridge.as_mut() {
            if bridge
                .complete(&command.request_id, applied, tab_id.as_deref(), error)
                .is_err()
            {
                self.mcp_ui_status = "MCP: could not acknowledge Host UI request".into();
            } else if !applied {
                self.mcp_ui_status =
                    "MCP: UI command refused; unsupported or invisible target".into();
            }
        }
    }

    fn poll_pending_native_mcp_terminal_focus(&mut self, cx: &mut Context<Self>) {
        use alera_gpui_desktop::mcp_ui_bridge::NativeMcpTerminalFocusReadiness;
        if self.mcp_ui_bridge.is_none() {
            self.mcp_pending_terminal_focus.clear();
            return;
        }
        let pending = std::mem::take(&mut self.mcp_pending_terminal_focus);
        if pending.is_empty() {
            return;
        }
        for request in pending {
            match request.readiness(
                self.workspace_generation,
                Instant::now(),
                self.terminals.session_list_is_stale(),
                &self.terminals.sessions,
            ) {
                NativeMcpTerminalFocusReadiness::Wait => {
                    self.mcp_pending_terminal_focus.push(request)
                }
                NativeMcpTerminalFocusReadiness::Ready => {
                    let result = self.apply_native_mcp_action(&request.command, cx);
                    self.finish_native_mcp_action(&request.command, result);
                }
                NativeMcpTerminalFocusReadiness::Refused(code) => {
                    self.finish_native_mcp_action(&request.command, Err(code));
                }
            }
        }
        if !self.mcp_pending_terminal_focus.is_empty() {
            self.refresh_terminals(cx);
        }
        cx.notify();
    }

    fn poll_native_mcp_commands(&mut self, cx: &mut Context<Self>) {
        let events = self
            .mcp_ui_bridge
            .as_mut()
            .map(NativeMcpUiBridge::take_events)
            .unwrap_or_default();
        if events.is_empty() {
            self.poll_pending_native_mcp_terminal_focus(cx);
            return;
        }
        for event in events {
            match event {
                NativeMcpUiEvent::Ready => {
                    self.mcp_ui_ready = true;
                    self.mcp_ui_status = "MCP: Native window registered with Host".into();
                    self.refresh_mcp_host_workspaces(cx);
                }
                NativeMcpUiEvent::Command(command) => {
                    if self.handle_native_mcp_editor_command(&command, cx) {
                        continue;
                    }
                    if matches!(command.action.as_str(), "get_setting" | "update_setting") {
                        self.apply_native_mcp_setting(&command, cx);
                        continue;
                    }
                    if command.action == "create_workspace" {
                        self.start_native_mcp_workspace_create(command, cx);
                        continue;
                    }
                    if command.action == "compare_branches" {
                        self.start_native_mcp_compare(command, cx);
                        continue;
                    }
                    if command.action == "open_git_graph" {
                        self.start_native_mcp_git_graph(command, cx);
                        continue;
                    }
                    let result = self.apply_native_mcp_action(&command, cx);
                    if result == Err("tab_missing")
                        && matches!(command.action.as_str(), "focus_agent" | "select_tab")
                        && self.mcp_pending_terminal_focus.len() < 16
                    {
                        // Host already validated this request, but the window
                        // may have an older inventory. Reuse the normal
                        // session-list owner; do not create or attach a new PTY.
                        let pending =
                            alera_gpui_desktop::mcp_ui_bridge::PendingNativeMcpTerminalFocus::new(
                                command,
                                self.workspace_generation,
                                Instant::now(),
                            );
                        self.mcp_pending_terminal_focus.push(pending);
                        self.refresh_terminals(cx);
                        continue;
                    }
                    self.finish_native_mcp_action(&command, result);
                }
                NativeMcpUiEvent::Disconnected => {
                    self.mcp_ui_ready = false;
                    self.mcp_ui_bridge = None;
                    self.mcp_pending_terminal_focus.clear();
                    self.mcp_ui_status = "MCP: Host window relay disconnected".into();
                }
            }
        }
        self.poll_pending_native_mcp_terminal_focus(cx);
        cx.notify();
    }

    fn save_terminal_layout(&mut self) {
        // Do not overwrite a previously saved layout with an empty view
        // while waiting for the first successful Host session listing.
        if self.terminal_layout_restore.is_some() && self.terminals.tabs.is_empty() {
            return;
        }
        // An explicit tab action supersedes deferred startup restoration.
        self.terminal_layout_restore = None;
        let Some(store) = &self.session_store else {
            return;
        };
        let layout = TerminalLayout {
            tabs: self
                .terminals
                .tabs
                .iter()
                .map(|tab| TerminalLayoutTab {
                    handle: tab.handle.clone(),
                    workspace_id: tab.workspace_id.clone(),
                    tab_id: tab.tab_id.clone(),
                })
                .collect(),
            active_handle: self.terminals.active().map(|tab| tab.handle.clone()),
            transcript_view: self.terminals.view_mode == TerminalViewMode::Transcript,
        };
        if let Err(error) = store.save_terminal_layout(self.model.root(), &layout) {
            self.terminals.status = format!("Terminal tab layout not saved: {error}");
        }
    }

    fn load_terminal_layout(&mut self) {
        self.terminal_layout_restore = self.session_store.as_ref().and_then(|store| {
            match store.load_terminal_layout(self.model.root()) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("Alera GPUI terminal layout recovery refused: {error}");
                    None
                }
            }
        });
    }

    /// A saved Tab layout is inert while Host is offline. Only a deliberate
    /// user click may bring back the Host and its own persisted PTYs.
    fn restore_saved_host_tabs(&mut self, cx: &mut Context<Self>) {
        if self.terminal_restore_loading
            || self
                .terminal_layout_restore
                .as_ref()
                .is_none_or(|layout| layout.tabs.is_empty())
        {
            return;
        }
        let Some(bridge) = self
            .runtime_bridge
            .clone()
            .or_else(|| RuntimeCliBridge::discover().ok())
        else {
            self.terminals.status = "Cannot restore saved tabs: Alera CLI unavailable".into();
            cx.notify();
            return;
        };
        self.terminal_restore_loading = true;
        self.terminals.status = "Restoring saved Host tabs…".into();
        let generation = self.workspace_generation;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.restore_saved_host_tabs_explicitly() })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.terminal_restore_loading = false;
                match result {
                    Ok(()) => {
                        view.terminals.status =
                            "Host started; reconnecting saved tab identities…".into();
                        view.refresh_terminals(cx);
                    }
                    Err(error) => {
                        view.terminals.status =
                            format!("Unable to restore saved Host tabs: {error}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Restore display-only tabs only after an authenticated Host session
    /// list matches every opaque session/workspace/tab identity. A stale
    /// handle is never treated as a request to start or attach a new PTY.
    fn restore_terminal_layout_from_host(&mut self, cx: &mut Context<Self>) {
        if self.terminals.sessions.is_empty() {
            return;
        }
        let Some(layout) = self.terminal_layout_restore.take() else {
            return;
        };
        if self.terminals.restore_previews_from_host_layout(&layout) > 0 {
            self.refresh_terminal_output(cx);
        }
    }

    /// Classic's New Tab menu lists installed Agent CLIs from PATH without
    /// needing a Host connection. Keep this slow scan off the UI thread.
    /// Inventory is machine-wide. Request IDs reject stale scan results.
    fn refresh_installed_agent_clis(&mut self, cx: &mut Context<Self>) {
        if self.installed_agent_clis_loading {
            return;
        }
        self.installed_agent_clis_loading = true;
        self.installed_agent_clis_request = self.installed_agent_clis_request.wrapping_add(1);
        let request = self.installed_agent_clis_request;
        let paths = self
            .native_settings
            .agent_executable_paths
            .clone()
            .into_iter()
            .collect::<HashMap<_, _>>();
        cx.spawn(async move |view, cx| {
            let found = cx
                .background_spawn(async move { detect_installed_agent_clis(&paths) })
                .await;
            view.update(cx, |view, cx| {
                if view.installed_agent_clis_request != request {
                    return;
                }
                view.installed_agent_clis_loading = false;
                view.installed_agent_clis = found;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn refresh_agent_profiles(&mut self, cx: &mut Context<Self>) {
        if self.agent_profiles_loading {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_status = "Alera CLI not installed; cannot list Agent Profiles".into();
            cx.notify();
            return;
        };
        self.agent_profiles_loading = true;
        self.agent_profiles_request = self.agent_profiles_request.wrapping_add(1);
        let request = self.agent_profiles_request;
        let generation = self.workspace_generation;
        self.agent_status = "Listing Host Agent Profiles…".into();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move { bridge.list_agent_profiles() })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.agent_profiles_request != request
                {
                    return;
                }
                view.agent_profiles_loading = false;
                match result {
                    Ok(profiles) => {
                        view.agent_status =
                            format!("{} Agent Profile(s) available", profiles.len());
                        if !view
                            .agent_selected_profile
                            .as_ref()
                            .is_some_and(|id| profiles.iter().any(|profile| profile.id == *id))
                        {
                            view.agent_selected_profile = view
                                .native_settings
                                .default_agent_profile_id
                                .as_ref()
                                .filter(|id| profiles.iter().any(|profile| &profile.id == *id))
                                .cloned()
                                .or_else(|| profiles.first().map(|profile| profile.id.clone()));
                        }
                        view.agent_profiles = profiles;
                        view.sync_agent_profile_editor(cx);
                    }
                    Err(error) => {
                        view.agent_profiles.clear();
                        view.agent_selected_profile = None;
                        view.agent_status = format!("Agent Profiles unavailable: {error}");
                        view.note_agent_profiles_unavailable(&error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Classic's installed Agent menu starts a Host-owned PTY for the chosen
    /// adapter immediately. Configured Host Profiles remain a distinct entry.
    fn prepare_detected_agent_in_pane(
        &mut self,
        agent_id: &str,
        target: &PaneAttachGuard,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !target.still_valid(self.workspace_generation, &self.mixed_panes) {
            self.model.set_status("Pane changed; reopen New Agent");
            cx.notify();
            return;
        }
        if !self
            .installed_agent_clis
            .iter()
            .any(|agent| agent.id == agent_id)
        {
            self.model
                .set_status("Agent availability changed; rescan installed Agents");
            cx.notify();
            return;
        }
        self.create_host_agent_in_pane(target.clone(), agent_id.to_owned(), cx);
    }

    fn launch_selected_agent(&mut self, cx: &mut Context<Self>) {
        if self.agent_launch_busy || self.agent_pending_tab.is_some() {
            self.agent_status =
                "Finish confirming the previous Agent tab first; use Refresh or Dismiss tracking"
                    .into();
            cx.notify();
            return;
        }
        let Some(profile_id) = self
            .agent_selected_profile
            .clone()
            .filter(|id| self.agent_profiles.iter().any(|profile| &profile.id == id))
        else {
            self.agent_status = "Select an existing Agent Profile first".into();
            cx.notify();
            return;
        };
        let input = self.agent_prompt_input.read(cx);
        if input.composing() {
            self.agent_status = "Finish IME composition before launching an Agent".into();
            cx.notify();
            return;
        }
        let prompt = input.query().trim().to_owned();
        if prompt.is_empty() {
            self.agent_status = "Enter a task prompt before starting the Agent".into();
            cx.notify();
            return;
        }
        let selected_pane = self.agent_launch_pane.clone().or_else(|| {
            PaneAttachGuard::capture(
                self.workspace_generation,
                self.mixed_panes.focused_pane(),
                &self.mixed_panes,
            )
        });
        let Some(selected_pane) = selected_pane else {
            self.agent_status = "Original pane changed; reopen + → Agent".into();
            cx.notify();
            return;
        };
        if !selected_pane.still_valid(self.workspace_generation, &self.mixed_panes) {
            self.agent_status = "Agent's original pane closed; reopen + → Agent".into();
            cx.notify();
            return;
        }
        self.agent_launch_pane = Some(selected_pane);
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_status = "Alera CLI not installed; cannot start Agent".into();
            cx.notify();
            return;
        };
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        self.agent_launch_busy = true;
        self.agent_launch_request = self.agent_launch_request.wrapping_add(1);
        let ticket = self.agent_launch_request;
        self.agent_status =
            "Checking registered Host workspace and launching selected Agent…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                let workspace_id = bridge.ensure_host_workspace_for_explicit_profile_launch(&root)?;
                bridge.launch_agent_profile(&profile_id, &workspace_id, &prompt)
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.agent_launch_request != ticket {
                    return;
                }
                view.agent_launch_busy = false;
                match result {
                    Ok(created) => {
                        view.agent_pending_tab = Some(created);
                        view.agent_prompt_input.update(cx, |input, cx| input.clear(cx));
                        view.agent_status = "Agent launched; confirming the exact Host tab identity…".into();
                        view.refresh_terminals(cx);
                    }
                    Err(error) => {
                        view.agent_launch_pane = None;
                        let guidance = classify_agent_profile_launch_failure(&error).guidance();
                        view.agent_status = format!(
                            "Agent launch not confirmed: {guidance} Check the registered Workspace or the New Tab recovery menu before retrying; the Host might have created the tab."
                        );
                        view.refresh_terminals(cx);
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Read-only GUI recovery: an unconfirmed Host create survives application
    /// restart and workspace switching. Never infer "not created" from a
    /// missing CLI reply or use a saved marker to auto-attach a session.
    fn restore_host_create_journal(&mut self) {
        self.terminal_create_journal = None;
        self.terminal_create_inventory_verified = false;
        let Some(store) = self.session_store.as_ref() else {
            return;
        };
        match store.pending_host_create(self.model.root()) {
            Ok(Some(record)) => {
                if self.terminal_create_flow.restore_outcome_unknown() {
                    self.terminal_create_journal = Some(record);
                    self.terminals.status =
                        "Previous Host create unresolved; inspect existing sessions before acknowledging (no new PTY)"
                            .into();
                    self.model
                        .set_status("Host create interrupted; inspect the registered Workspace or the New Tab recovery menu");
                }
            }
            Err(error) => {
                self.terminal_create_flow.restore_outcome_unknown();
                self.terminals.status = format!(
                    "Host create recovery record unavailable: {error}. Do not retry; preserve the file"
                );
                self.model
                    .set_status("Host create recovery blocked; inspect local journal");
            }
            Ok(None) => {}
        }
    }

    /// Retire the matching marker only after exact Host confirmation or a
    /// proven pre-submit failure. A failed retire still blocks retries.
    fn retire_host_create_journal(&mut self) {
        let Some(record) = self.terminal_create_journal.as_ref() else {
            return;
        };
        let Some(store) = self.session_store.as_ref() else {
            self.terminal_create_flow.restore_outcome_unknown();
            self.terminals.status =
                "Host create journal store unavailable; manual recovery required".into();
            return;
        };
        match store.resolve_host_create(self.model.root(), record) {
            Ok(()) => {
                self.terminal_create_journal = None;
                self.terminal_create_inventory_verified = false;
            }
            Err(error) => {
                self.terminal_create_flow.restore_outcome_unknown();
                self.terminals.status =
                    format!("Host create recovery marker could not be cleared: {error}");
            }
        }
    }

    fn create_host_terminal_in_pane(&mut self, target: PaneAttachGuard, cx: &mut Context<Self>) {
        self.create_host_terminal_targeted(target, None, None, cx);
    }

    fn create_host_agent_in_pane(
        &mut self,
        target: PaneAttachGuard,
        agent_id: String,
        cx: &mut Context<Self>,
    ) {
        self.create_host_terminal_targeted(target, Some(agent_id), None, cx);
    }

    /// Match Classic's empty-workspace initialization once per selection.
    /// Defer until startup restoration is complete; an explicit manual launch
    /// or any existing view takes precedence. Host checks its durable tabs.
    fn maybe_open_initial_workspace_terminal(&mut self, cx: &mut Context<Self>) {
        if !self.initial_terminal_pending
            || self.startup_editor_restore_pending
            || self.startup_preview_restore_pending
            || self.terminal_list_loading
        {
            return;
        }
        self.initial_terminal_pending = false;
        if self.terminal_create_flow.is_active()
            || self.agent_launch_busy
            || self.agent_pending_tab.is_some()
            || self.global_agent_maximized
            || !self.terminals.tabs.is_empty()
            || self
                .terminal_layout_restore
                .as_ref()
                .is_some_and(|layout| !layout.tabs.is_empty())
            || !self.model.tabs().is_empty()
            || !self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
            || !self.mixed_panes.tabs_in(PaneSlot::Secondary).is_empty()
        {
            return;
        }
        if let Some(target) = PaneAttachGuard::capture(
            self.workspace_generation,
            PaneSlot::Primary,
            &self.mixed_panes,
        ) {
            self.create_host_terminal_targeted_inner(target, None, None, true, cx);
        }
    }

    fn create_host_terminal_targeted(
        &mut self,
        target: PaneAttachGuard,
        agent_id: Option<String>,
        split_focus_window: Option<gpui::AnyWindowHandle>,
        cx: &mut Context<Self>,
    ) {
        self.initial_terminal_pending = false;
        self.create_host_terminal_targeted_inner(target, agent_id, split_focus_window, false, cx);
    }

    fn create_host_terminal_targeted_inner(
        &mut self,
        target: PaneAttachGuard,
        agent_id: Option<String>,
        split_focus_window: Option<gpui::AnyWindowHandle>,
        initial_only: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.host_pane_target_is_current(&target) {
            self.terminals.status = "Workbench pane changed; reopen the New Tab menu".into();
            cx.notify();
            return;
        }
        if self.terminal_create_flow.is_active() {
            if self.queue_terminal_create(&target, agent_id.as_deref(), cx) {
                return;
            }
            self.terminals.status =
                "A Host terminal request is pending; confirm, retry its listing, or cancel first"
                    .into();
            self.model
                .set_status("Host request pending; use the New Tab (+) recovery actions");
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            // A Diff or Editor can hide the terminal-only status panel. The
            // primary status bar must still explain why explicit New Terminal
            // could not create a tab; never start a Host during smoke tests.
            self.terminals.status = "Alera CLI missing; cannot create Host terminal".into();
            self.model.set_status(if agent_id.is_some() {
                "New Agent unavailable: Alera CLI not found"
            } else {
                "New Terminal unavailable: Alera CLI not found"
            });
            cx.notify();
            return;
        };
        let root = self.model.root().to_path_buf();
        let agent_executable = agent_id.as_deref().and_then(|id| {
            self.installed_agent_clis
                .iter()
                .find(|agent| agent.id == id)
                .map(|agent| agent.executable_path.to_string_lossy().into_owned())
        });
        if agent_id.is_some() && agent_executable.is_none() {
            self.model
                .set_status("Installed Agent executable is no longer available; rescan");
            cx.notify();
            return;
        }
        let is_agent = agent_id.is_some();
        let generation = self.workspace_generation;
        // Commit a per-workspace, create_new + fsync journal BEFORE any
        // potentially side-effecting Host startup/create RPC. Even if this
        // window crashes or a second GPUI window races, no blind retry.
        let Some(store) = self.session_store.as_ref() else {
            self.terminals.status =
                "Cannot create Host PTY without durable Native recovery storage".into();
            self.model
                .set_status("Host create refused: persistent recovery storage unavailable");
            cx.notify();
            return;
        };
        let journal = match store.reserve_host_create(&root, agent_id.as_deref()) {
            Ok(record) => record,
            Err(error) => {
                self.restore_host_create_journal();
                self.terminals.status = format!(
                    "Host create blocked by recovery journal: {error}. Check the registered Workspace or the New Tab recovery menu; no new PTY issued"
                );
                self.model
                    .set_status("Unresolved Host create: inspect existing sessions before retry");
                self.refresh_terminals(cx);
                cx.notify();
                return;
            }
        };

        let Some(request_id) = self.terminal_create_flow.start_request() else {
            return;
        };
        self.terminal_create_journal = Some(journal);
        self.terminal_create_inventory_verified = false;
        self.terminal_create_pane = Some(PendingTerminalPane {
            request_id,
            target,
            expected_agent_id: agent_id.clone(),
            split_focus_window,
            initial_command: None,
        });
        self.terminals.status = if is_agent {
            "Checking registered Host workspace before launching Agent…"
        } else {
            "Checking registered Host workspaces before creating terminal…"
        }
        .into();
        self.model.set_status(self.terminals.status.clone());
        cx.notify();
        let shell_setting = self.native_settings.powershell7_executable_path.clone();
        let shell_store = self.native_settings_store.clone();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    // New Terminal or intentional Workspace selection may
                    // start the CLI Host and register an existing checkout.
                    // Passive refresh/read/write never start a Host or PTY.
                    if cfg!(windows) && agent_id.is_none() {
                        if let Some(store)=shell_store {
                            let saved=store.read().map_err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::NotSubmitted)?;
                            if saved.powershell7_executable_path!=shell_setting {
                                return Err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::NotSubmitted(
                                    std::io::Error::other("PowerShell setting changed in another window; reopen settings")));
                            }
                        }
                        bridge.create_workbench_desktop_shell_tracked(&root,shell_setting.as_deref().unwrap_or("auto"),initial_only)
                    } else if initial_only {
                        bridge.ensure_initial_workbench_terminal_tracked(&root)
                    } else {
                        bridge.create_workbench_terminal_tracked(
                            &root,
                            agent_id.as_deref().zip(agent_executable.as_deref()),
                        ).map(Some)
                    }
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                match result {
                    Ok(None) => {
                        // Authoritative no-op: existing persisted tabs must
                        // not be replaced, even if their PTYs are stopped.
                        if !view.terminal_create_flow.fail_request(request_id) {
                            return;
                        }
                        view.terminal_create_pane = None;
                        view.retire_host_create_journal();
                        view.refresh_mcp_host_workspaces(cx);
                        view.refresh_terminals(cx);
                    }
                    Ok(Some(created)) => {
                        if !view
                            .terminal_create_flow
                            .finish_request(request_id, created)
                        {
                            // Canceled Host RPCs may still have created a PTY.
                            // Never auto-attach a stale response.
                            return;
                        }
                        if !view.terminal_create_pane.as_ref().is_some_and(|pending| pending.target.is_new_split()) {
                            view.center_view = CenterView::Terminal;
                        }
                        view.terminals.status = if is_agent {
                            "Host Agent started; confirming session identity (30s limit)…"
                        } else {
                            "Host terminal created; confirming session identity (30s limit)…"
                        }.into();
                        view.model.set_status(view.terminals.status.clone());
                        view.refresh_terminals(cx);
                    }
                    Err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::NotSubmitted(error)) => {
                        if !view.terminal_create_flow.fail_request(request_id) {
                            return;
                        }
                        view.terminal_create_pane = None;
                        view.retire_host_create_journal();
                        let message = if view.terminal_create_flow.is_active() {
                            format!("Host preflight failed: {error}; recovery marker could not be retired")
                        } else {
                            format!("Host preflight failed: {error}; no PTY created, safe to retry")
                        };
                        view.terminals.status = message.clone();
                        view.model.set_status(message);
                    }
                    Err(alera_gpui_desktop::terminal_bootstrap::HostCreateFailure::OutcomeUnknown(error)) => {
                        // The pending pane intent must belong to this exact
                        // request, not a stale callback after pane reuse.
                        if !view.terminal_create_pane.as_ref().is_some_and(|pending| {
                            pending.request_id == request_id
                        }) {
                            return;
                        }

                        if !view.terminal_create_flow.mark_request_outcome_unknown(request_id) {
                            return;
                        }
                        view.terminals.status = if error.kind() == std::io::ErrorKind::InvalidData {
                            // The Host RPC may already have created a PTY,
                            // even when the CLI reply failed validation.
                            // Never encourage a second create as a retry.
                            format!(
                                "Host reply unverified: {error}. Inspect the registered Workspace or the New Tab recovery menu, then dismiss the pending request before another New Terminal."
                            )
                        } else {
                            format!("Host create outcome unknown: {error}. Inspect existing sessions, then dismiss the pending request before another PTY.")
                        };
                        view.model.set_status(view.terminals.status.clone());
                        // Re-list existing Host sessions, never create a second PTY.
                        view.refresh_terminals(cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn retry_host_terminal_confirmation(&mut self, cx: &mut Context<Self>) {
        if self.terminal_create_flow.retry_confirmation() {
            self.terminals.status = "Rechecking the existing Host terminal (no new PTY)…".into();
            self.refresh_terminals(cx);
            cx.notify();
        }
    }

    fn cancel_host_terminal_confirmation(&mut self, cx: &mut Context<Self>) {
        if !self.terminal_create_flow.is_active() {
            return;
        }
        if self.terminal_create_flow.is_creating() {
            self.terminals.status =
                "Host create still in progress; wait for its result, do not create a duplicate"
                    .into();
            cx.notify();
            return;
        }
        if !self.terminal_create_inventory_verified {
            self.terminals.status =
                "Cannot dismiss until a fresh authenticated Host session list succeeds".into();
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        let (Some(store), Some(record)) = (
            self.session_store.as_ref(),
            self.terminal_create_journal.as_ref(),
        ) else {
            self.terminals.status =
                "Recovery record unavailable; preserve it and inspect manually".into();
            cx.notify();
            return;
        };
        if let Err(error) = store.resolve_host_create(self.model.root(), record) {
            self.terminals.status =
                format!("Cannot clear recovery record: {error}; no new PTY allowed");
            cx.notify();
            return;
        }

        if self.terminal_create_flow.cancel() {
            self.terminal_create_journal = None;
            self.terminal_create_inventory_verified = false;
            self.terminal_create_pane = None;
            // Authenticated Host inventory was checked; acknowledgement
            // retires only the UI marker and never stops a Host PTY.
            self.terminals.status =
                "Acknowledged after Host inventory; existing PTYs remain available via Attach"
                    .into();
            self.model
                .set_status("Host request dismissed; New Tab is available again");
            cx.notify();
        }
    }

    fn refresh_terminals(&mut self, cx: &mut Context<Self>) {
        if self.terminal_list_loading {
            return;
        }
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.note_session_list_failure();
            self.terminals.status = "Cannot list sessions: install experimental Alera CLI".into();
            cx.notify();
            return;
        };
        self.terminal_list_loading = true;
        let generation = self.workspace_generation;
        let presence_generation = self.agent_presence_event_generation;
        // A list begun BEFORE the Host create reply (still Creating) cannot
        // verify the eventual result, even if its callback arrives later.
        // Bind this read to the exact outstanding marker, not a newer one.
        let create_journal_at_listing = (!self.terminal_create_flow.is_creating())
            .then(|| self.terminal_create_journal.clone())
            .flatten();
        // Ignore list reads begun before/in-flight with a remote Agent launch.
        let global_create_ticket_at_listing =
            (!self.global_agent_create_busy).then_some(self.global_agent_create_request);
        self.terminals.status = "Listing existing Host sessions…".into();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let (result, elapsed_ms) = cx
                .background_spawn(async move {
                    let started = Instant::now();
                    let result = bridge.list_terminals();
                    (result, started.elapsed().as_millis() as u64)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.terminals.workspace_generation() != generation {
                    return;
                }
                view.terminal_list_loading = false;
                // The Host status stream is newer than this async list
                // request; discard its result and read a fresh snapshot.
                if view.agent_presence_event_generation != presence_generation {
                    view.refresh_terminals(cx);
                    return;
                }
                let host_offline = matches!(&result, Err(error) if error.kind() == std::io::ErrorKind::NotConnected);
                match result {
                    Ok(sessions) => {
                        let was_disconnected = view.terminals.session_list_is_stale()
                            || view.terminals.sessions.is_empty();
                        if view.terminals.apply_session_list(generation, sessions) {
                            // Only an authenticated post-request inventory can
                            // authorize the user's explicit unknown-create acknowledgement.
                            if create_journal_at_listing.as_ref().is_some_and(|journal| {
                                view.terminal_create_flow.is_active()
                                    && view.terminal_create_journal.as_ref() == Some(journal)
                            }) {
                                view.terminal_create_inventory_verified = true;
                            }
                            if was_disconnected && !view.terminals.sessions.is_empty() {
                                view.terminal_poll.reset();
                                view.agent_notification_delivery.on_host_reconnected();
                                view.agent_activity.refresh_soon();
                            }
                            // Never fully reconcile/focus tabs on a periodic
                            // Host status refresh. Change only the Hook chip
                            // metadata; pane order, pins and user focus stay.
                            view.mixed_tabs
                                .refresh_agent_statuses(&view.terminals.sessions);
                            view.observe_agent_notification_status();
                            // Global Dashboard launch is cross-worktree and never
                            // attaches into a pane. Confirm its exact Host tab
                            // after a fresh authoritative global inventory.
                            if view.global_agent_create_journal.is_some()
                                && !view.global_agent_create_busy
                                && global_create_ticket_at_listing == Some(view.global_agent_create_request)
                            {
                                view.global_agent_create_inventory_verified = true;
                                let observed = view.terminals.sessions.clone();
                                view.confirm_global_agent_created(&observed);
                            }
                            // Dashboard hide is bounded view state, never a PTY operation.
                            view.global_agent_hidden.retain(|(handle, workspace, tab)| {
                                view.terminals.sessions.iter().any(|session| {
                                    session.running
                                        && session.handle == *handle
                                        && session.workspace_id == *workspace
                                        && session.tab_id == *tab
                                })
                            });
                            view.restore_terminal_layout_from_host(cx);
                            view.reconcile_current_workspace_sessions(cx);
                            view.refresh_host_tab_pins(cx);
                            // Direct Agent PTYs may start before Hooks report
                            // presence. Their typed Host create reply was
                            // corroborated before entering Awaiting, so only
                            // the exact live triple is needed; conflicting
                            // Hook agent types still fail closed. Plain
                            // terminals retain the original identity gate.
                            let direct_agent = view.terminal_create_pane.as_ref()
                                .and_then(|pending| pending.expected_agent_id.as_deref());
                            let confirmed = if let Some(agent_id) = direct_agent {
                                view.terminal_create_flow.confirm_sessions_with_host_verified_agent(
                                    &view.terminals.sessions,
                                    agent_id,
                                )
                            } else {
                                view.terminal_create_flow.confirm_sessions(
                                    &view.terminals.sessions,
                                )
                            };
                            if let Some(created) = confirmed {
                                view.retire_host_create_journal();
                                // Never redirect a delayed Host create result to
                                // whichever pane currently has global focus.
                                // Only the exact authenticated Host triple may
                                // be previewed in the still-existing origin.
                                let pending = view.terminal_create_pane.take();
                                let session = view.terminals.sessions.iter()
                                    .find(|session| created.matches_live_session(session))
                                    .cloned();
                                if let (Some(pending), Some(session)) = (pending, session) {
                                    if !view.host_pane_target_is_current(&pending.target) {
                                        view.terminals.status =
                                            "Host terminal created, but its pane changed; use the registered Workspace or the New Tab recovery menu (PTY kept alive)".into();
                                    } else if view.attach_live_terminal_to_pane(
                                        &session, &pending.target, cx,
                                    ).is_none() {
                                        view.terminals.status =
                                            "Host terminal created but Native attach was refused; use the registered Workspace or the New Tab recovery menu".into();
                                    } else if let Some(command) = pending.initial_command {
                                        view.run_command_in_new_terminal(session.handle.clone(), command, cx);
                                    } else if let Some(window) = pending.split_focus_window {
                                        // The create flow already verified the exact new
                                        // Host triple. Focus only its still-current view,
                                        // after releasing the parent entity lease.
                                        if let Some(id) = view.mixed_panes.active_in(PaneSlot::Secondary).cloned() {
                                            let generation = view.workspace_generation;
                                            let preview_ticket = pending.target.preview_ticket();
                                            let owner = cx.entity().downgrade();
                                            cx.defer(move |cx| {
                                                let _ = window.update(cx, |_, window, cx| {
                                                    let _ = owner.update(cx, |view, cx| {
                                                        if view.workspace_generation == generation
                                                            && view.mixed_panes.focused_pane() == PaneSlot::Secondary
                                                            && view.mixed_panes.active_in(PaneSlot::Secondary) == Some(&id)
                                                            && view.mixed_tab_is_current(&id, cx)
                                                            && view.workbench_shortcut_ready(window, cx)
                                                            && !view.global_agent_maximized {
                                                            if let Some(ticket) = preview_ticket {
                                                                // Placement already selected and refreshed this
                                                                // exact Secondary Host tab. Focus its input directly
                                                                // without repeating the selection side effects.
                                                                if view.exposed_legacy_preview_ticket() == Some(ticket) {
                                                                    window.focus(&view.secondary_terminal_input.read(cx).focus_handle(cx), cx);
                                                                }
                                                            } else {
                                                                view.focus_mixed_tab(&id, window, cx);
                                                            }
                                                        }
                                                    });
                                                });
                                            });
                                        }
                                    } else if let Some(agent_id) = pending.expected_agent_id.as_deref() {
                                        // Host PTY input can be ready before
                                        // the provider Hook reports an Agent.
                                        // Update the stale "Agent starting"
                                        // banner only after verified attachment
                                        // to the original pane succeeded.
                                        if let Some(feedback) =
                                            alera_gpui_desktop::terminal::direct_agent_ready_feedback(
                                                &session,
                                                agent_id,
                                            )
                                        {
                                            view.model.set_status(feedback);
                                        }
                                    }
                                } else {
                                    view.terminals.status =
                                        "Host terminal confirmed without a current pane request; use the registered Workspace or the New Tab recovery menu".into();
                                }
                            }
                            // Launch reply contains a Host workspace+tab id,
                            // not a trustworthy PTY handle. Resolve through
                            // a fresh authenticated session list and check
                            // the selected Profile adapter. Hook status can
                            // remain absent until after provider sign-in.
                            let found_agent = view.agent_pending_tab.as_ref()
                                .and_then(|pending| {
                                    view.agent_profiles.iter()
                                        .find(|profile| profile.id == pending.profile_id)
                                        .and_then(|profile| matching_agent_handle(
                                            pending, &view.terminals.sessions, &profile.agent_type,
                                        ))
                                })
                                .and_then(|handle| view.terminals.sessions.iter()
                                    .find(|session| session.handle == handle && session.running)
                                    .cloned());
                            if let Some(session) = found_agent {
                                let target = view.agent_launch_pane.clone();
                                if let Some(target) = target.filter(|pane| {
                                    pane.still_valid(view.workspace_generation, &view.mixed_panes)
                                }) {
                                    if view.attach_live_terminal_to_pane(&session, &target, cx).is_some() {
                                        view.agent_pending_tab = None;
                                        view.agent_launch_pane = None;
                                        view.agent_status = if session.agent_type.is_some() {
                                            "Host Agent Profile PTY attached; Hook recognized. Provider sign-in not verified."
                                        } else {
                                            "Host Agent Profile PTY attached; Hook not detected. Check Terminal for sign-in instructions."
                                        }.into();
                                        // A running shell/PTY or Hook status is
                                        // not proof of provider authentication.
                                        view.model.set_status(
                                            "Agent Profile terminal ready; provider sign-in not verified"
                                        );
                                    } else {
                                        view.agent_status =
                                            "Agent exists, but preview could not attach; close another tab and Refresh, or use the registered Workspace or the New Tab recovery menu".into();
                                    }
                                } else {
                                    // The Agent still belongs to Runtime Host.
                                    // Never redirect a stale async reply to
                                    // whichever pane now has keyboard focus.
                                    view.agent_pending_tab = None;
                                    view.agent_launch_pane = None;
                                    view.agent_status =
                                        "Agent created; origin pane closed. Use the registered Workspace or the New Tab recovery menu to place it manually".into();
                                }
                            }
                        }
                    }
                    Err(error) => {
                        let error_kind =
                            alera_gpui_desktop::native_rpc_client::classify_io_error_kind(&error);
                        if error.kind() == std::io::ErrorKind::TimedOut {
                            // Match Classic: a single timeout means the Host may be
                            // busy under CPU load, not offline. Preserve sessions
                            // and status dots until heartbeat probing declares death.
                            native_diagnostics::record_error(
                                native_diagnostics::Level::Warning,
                                "runtime.session_list_failed",
                                error_kind,
                                elapsed_ms,
                            );
                            view.terminals.status = "Host busy; retrying…".into();
                        } else {
                            // A failed list must not mark every PTY stopped or
                            // erase the old VT preview. The Host may restart
                            // and re-expose the same running Session later.
                            if !view.terminals.session_list_is_stale() {
                                native_diagnostics::record_error(
                                    native_diagnostics::Level::Warning,
                                    "runtime.session_list_failed",
                                    error_kind,
                                    elapsed_ms,
                                );
                            }
                            view.terminals.note_session_list_failure();
                            view.agent_notification_delivery.on_host_reconnected();
                            // A stale Host list cannot substantiate a live
                            // Working/Waiting/Blocked/Done status dot.
                            view.mixed_tabs.refresh_agent_statuses(&[]);
                            view.terminals.status =
                                if error.kind() == std::io::ErrorKind::NotConnected {
                                    "Runtime Host is offline · use + → New Terminal to start one"
                                        .into()
                                } else {
                                    format!("Session refresh failed: {error}")
                                };
                        }
                    }
                }
                view.drain_queued_terminal_creates(host_offline, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Explicit + → Attach and confirmed + → New Terminal share this path.
    /// A menu snapshot with only a recycled handle is never authorization
    /// to attach an unrelated Host tab or steal focus from another pane.
    fn attach_live_terminal_to_pane(
        &mut self,
        expected: &TerminalSession,
        target: &PaneAttachGuard,
        cx: &mut Context<Self>,
    ) -> Option<WorkbenchTabIdentity> {
        if !self.host_pane_target_is_current(target) {
            self.terminals.status = "Pane closed or moved; reopen its New Tab menu".into();
            cx.notify();
            return None;
        }
        if self.focus_detached_host_triple(
            &expected.handle,
            &expected.workspace_id,
            &expected.tab_id,
            cx,
        ) {
            return None;
        }
        // An authenticated Host refresh may have invalidated an old pane
        // anchor without painting another GPUI frame yet. Reconcile *before*
        // opening the new local preview so a stale secondary cannot cause
        // that preview to be implicitly appended to Primary.
        self.sync_mixed_tabs(cx);
        if !self.host_pane_target_is_current(target) {
            self.terminals.status =
                "Original pane changed; Host session remains available to Attach again".into();
            cx.notify();
            return None;
        }
        if self.terminals.session_list_is_stale()
            || !self
                .terminals
                .sessions
                .iter()
                .any(|current| expected.matches_running_identity(current))
        {
            self.terminals.status =
                "Host session changed or stopped; refresh and choose the exact session again"
                    .into();
            cx.notify();
            return None;
        }
        // A split reserves a new sibling, not a move of the clicked tab.
        // Never steal the active input owner during a pending composition
        // or drop queued raw input to finish an asynchronous placement.
        if target.is_new_split()
            && (!self.split_input_handoff_ready(cx)
                || self.settings_section.is_some()
                || self.quick_open.is_some()
                || self.explorer_action.is_some()
                || self.sidebar_options_modal_open
                || self.global_agent_inspector.is_some()
                || self.global_agent_maximized
                || self.terminal_panes.secondary.is_some()
                || self.detached_host_window.is_some())
        {
            self.terminals.status =
                "Host terminal created; finish current input before placing it manually".into();
            cx.notify();
            return None;
        }
        let previous_primary = self.mixed_panes.active_in(PaneSlot::Primary).cloned();
        let preserve_preview = target.preview_ticket().is_some();
        self.select_terminal(expected.handle.clone(), cx);
        if preserve_preview {
            // Selecting the new Host terminal normally replaces the Primary
            // overlay. This request explicitly reserves a Secondary sibling.
            self.explorer_preview_active = true;
            self.center_view = CenterView::Editor;
        }
        let active_is_expected = self.terminals.active().is_some_and(|tab| {
            tab.handle == expected.handle
                && tab.workspace_id == expected.workspace_id
                && tab.tab_id == expected.tab_id
        });
        if !active_is_expected {
            self.terminals.status =
                "Cannot attach Host preview: terminal limit or session changed".into();
            cx.notify();
            return None;
        }
        self.sync_mixed_tabs(cx);
        let active = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index))?;
        if !self.terminals.context_target_is_live(&active) {
            self.terminals.status = "Host session is no longer live".into();
            cx.notify();
            return None;
        }
        let identity = WorkbenchTabIdentity::Host(active);
        if !target.still_valid_after_host_arrival(
            self.workspace_generation,
            &self.mixed_panes,
            &identity,
        ) || !target.accepts_visible_preview(self.exposed_legacy_preview_ticket())
        {
            self.terminals.status = "Pane changed before Host attachment completed".into();
            cx.notify();
            return None;
        }
        let pane = target.pane();
        let positioned = if target.is_new_split() {
            target.place_new_split(
                self.workspace_generation,
                &identity,
                previous_primary.as_ref(),
                &mut self.mixed_panes,
            )
        } else if self.mixed_panes.tabs_in(pane).contains(&identity) {
            self.mixed_panes.activate(&identity);
            true
        } else {
            self.mixed_panes.move_to(&identity, pane)
        };
        if !positioned {
            self.terminals.status =
                "Host preview opened, but pane placement failed; choose Attach again".into();
            cx.notify();
            return None;
        }
        self.mixed_tabs.select(&identity);
        if self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty() {
            if let Some(ticket) = target.preview_ticket() {
                // Explicitly keeping a visible document beside a new
                // Terminal makes it recoverable like a regular kept preview.
                self.model.keep_preview_open(ticket);
                self.persist_session();
            }
        }
        self.save_mixed_pane_layout(cx);
        self.refresh_terminal_split_output(cx);
        // Explicit Attach can happen just after the last Host pin read.
        // Query its authoritative state now rather than showing a default
        // unpinned chip until the next periodic session poll.
        self.refresh_host_tab_pins(cx);
        self.terminals.status = format!(
            "Attached Host session in {} pane",
            if (pane == PaneSlot::Secondary) != self.mixed_panes.secondary_first() {
                "second"
            } else {
                "first"
            }
        );
        // The two callers of this path have verified a newly-created Host
        // session. Do not apply Composer defaults to passive restoration.
        self.open_default_composer_for_created_terminal(&identity, cx);
        cx.notify();
        Some(identity)
    }

    fn host_pane_target_is_current(&self, target: &PaneAttachGuard) -> bool {
        target.still_valid(self.workspace_generation, &self.mixed_panes)
            && target.accepts_visible_preview(self.exposed_legacy_preview_ticket())
    }

    fn reconcile_current_workspace_sessions(&mut self, cx: &mut Context<Self>) {
        let Ok(workspace) =
            select_registered_host_workspace(self.model.root(), &self.mcp_host_workspaces)
        else {
            return;
        };
        self.sidebar_tab_orders.set_current(&workspace);
        if self.terminals.reconcile_workspace_sessions(&workspace) {
            self.sync_mixed_tabs(cx);
            self.save_terminal_layout();
            self.save_mixed_pane_layout(cx);
            self.refresh_terminal_output(cx);
        }
    }

    /// Explicit tab close is a Host mutation, not a preview detach. Keep both
    /// sidebar and Tab visible until the Host acknowledges the exact target.
    fn close_verified_host_tab(
        &mut self,
        target: TerminalTabContextTarget,
        reviewed: bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .native_settings
            .terminal_confirm_close_running_processes
            && !reviewed
        {
            self.terminals.status = "Terminal close requires busy-session review".into();
            cx.notify();
            return;
        }
        if self.host_tab_is_detached(&target) {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Return the detached terminal before closing its tab",
            ));
            cx.notify();
            return;
        }
        let key = (
            target.handle.clone(),
            target.workspace_id().to_owned(),
            target.tab_id().to_owned(),
        );
        if self.host_tab_closing.contains(&key) {
            return;
        }
        if self.terminals.session_list_is_stale() {
            self.terminals.status = "Refresh Host sessions before closing a Tab".into();
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        if self.terminals.index_for_context(&target).is_none() {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "Host CLI unavailable; Tab was not closed".into();
            cx.notify();
            return;
        };
        self.shown_places
            .wish_close(&WorkbenchTabIdentity::Host(target.clone()));
        self.host_tab_closing.insert(key.clone());
        self.terminals.status = "Closing Host session...".into();
        cx.spawn(async move |view, cx| {
            let requested = target.clone();
            let result = cx
                .background_spawn(async move { bridge.close_verified_terminal(&requested) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.host_tab_closing.remove(&key);
                match result {
                    Ok(()) => {
                        // Invalidate inventory started before the close.
                        view.agent_presence_event_generation =
                            view.agent_presence_event_generation.wrapping_add(1);
                        view.terminals.confirm_workspace_session_closed(&target);
                        if view
                            .terminal_panes
                            .secondary_index(&view.terminals)
                            .is_none()
                        {
                            view.terminal_panes.close_secondary();
                        }
                        view.sync_mixed_tabs(cx);
                        view.save_terminal_layout();
                        view.save_mixed_pane_layout(cx);
                        view.terminals.status = "Host session closed".into();
                        view.refresh_terminal_output(cx);
                    }
                    Err(error) => {
                        view.terminals.status =
                            format!("Host close not confirmed: {error}. Refresh before retrying.");
                        view.model.set_status(view.terminals.status.clone());
                    }
                }
                view.refresh_terminals(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn select_terminal(&mut self, handle: String, cx: &mut Context<Self>) {
        if self.terminal_handoff_busy(cx) {
            // A repeat click on the same live tab must not erase preedit.
            let same_live = self
                .terminals
                .active_tab
                .and_then(|i| self.terminals.context_target_at(i))
                .is_some_and(|t| t.handle == handle && self.terminals.context_target_is_live(&t));
            if !same_live {
                self.allow_terminal_handoff(cx);
            }
            return;
        }
        if let Some(target) = self
            .detached_host_window
            .as_ref()
            .filter(|entry| entry.placement.target.handle == handle)
            .map(|entry| entry.placement.target.clone())
        {
            if self.focus_detached_host_triple(&handle, target.workspace_id(), target.tab_id(), cx)
            {
                return;
            }
        }
        if self.terminals.open(&handle) {
            self.uncover_workspace();
            self.active_git_compare_tab = None;
            self.active_branch_range_tab = None;
            self.active_working_diff = None;
            self.markdown_previews.active = None;
            self.explorer_preview_active = false;
            self.terminal_line_selection = None;
            self.center_view = CenterView::Terminal;
            self.clear_terminal_text_inputs(cx);
            self.save_terminal_layout();
            self.refresh_terminal_output(cx);
        } else {
            cx.notify();
        }
    }

    /// Native terminal content routes keys and committed IME text directly to
    /// the Host PTY; no always-visible proxy command input is needed.
    fn resize_terminal(&mut self, cols: u16, rows: u16, cx: &mut Context<Self>) {
        if self
            .terminals
            .active_tab
            .is_some_and(|index| self.detached_index() == Some(index))
        {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "Host CLI unavailable for Resize".into();
            cx.notify();
            return;
        };
        let Some(tab) = self.terminals.active() else {
            self.terminals.status = "Choose a running Host terminal before Resize".into();
            cx.notify();
            return;
        };
        if !tab.running {
            self.terminals.status = "Cannot resize a stopped Host terminal".into();
            cx.notify();
            return;
        }
        let handle = tab.handle.clone();
        let tab_id = tab.tab_id.clone();
        let generation = self.workspace_generation;
        if let Some(target) = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index))
        {
            self.terminal_auto_resize.observe(
                self.terminal_viewport_observations.borrow().clone(),
                Instant::now(),
            );
            self.terminal_auto_resize.suspend_until_changed(&target);
        }
        self.main_terminal_resize_inflight.push(handle.clone());
        self.terminals.status = format!("Requesting Host viewport {cols}×{rows}…");
        cx.notify();
        cx.spawn(async move |view, cx| {
            let request_handle = handle.clone();
            let result = cx.background_spawn(async move {
                bridge.resize_terminal(&request_handle, cols, rows)
            }).await;
            view.update(cx, |view, cx| {
                view.finish_main_terminal_resize(&handle);
                if view.workspace_generation != generation || !view.terminals.active().is_some_and(|tab| {
                    tab.handle == handle && tab.tab_id == tab_id
                }) {
                    return;
                }
                view.terminals.status = match result {
                    Ok(outcome) => {
                        if outcome.may_update_preview() {
                            if let Some(target) = view
                                .terminals
                                .active_tab
                                .and_then(|index| view.terminals.context_target_at(index))
                            {
                                view.terminals.apply_host_accepted_viewport(&target, cols, rows);
                            }
                        }
                        match outcome {
                            TerminalResizeOutcome::Applied => {
                                format!("Host viewport applied: {cols}×{rows}")
                            }
                            TerminalResizeOutcome::Deferred => {
                                format!("Host viewport {cols}×{rows} deferred: mobile client controls PTY")
                            }
                            TerminalResizeOutcome::LegacyUnconfirmed => {
                                format!("Requested {cols}×{rows}; legacy Host did not confirm PTY resize")
                            }
                        }
                    }
                    Err(error) => format!("Host Resize refused: {error}"),
                };
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Run from the existing Workbench lifecycle poll, never from render.
    /// Each pending viewport is bound to one exact still-live Host tab and
    /// is dispatched through the allowlisted, non-starting CLI resize verb.
    fn finish_main_terminal_resize(&mut self, handle: &str) {
        if let Some(index) = self
            .main_terminal_resize_inflight
            .iter()
            .position(|value| value == handle)
        {
            self.main_terminal_resize_inflight.swap_remove(index);
        }
        self.terminal_resize_signal.raise();
    }

    fn flush_auto_terminal_resizes(&mut self, cx: &mut Context<Self>) {
        self.flush_detached_viewport(cx);
        self.observe_auto_terminal_viewports();
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let now = Instant::now();
        for change in self
            .terminal_auto_resize
            .take_ready_excluding(now, &self.main_terminal_resize_inflight)
        {
            if self.host_tab_is_detached(&change.target)
                || !self.terminals.context_target_is_live(&change.target)
                || !self
                    .terminals
                    .tabs
                    .iter()
                    .any(|tab| tab.handle == change.target.handle && tab.running)
            {
                continue;
            }
            let handle = change.target.handle.clone();
            let target = change.target.clone();
            let requested = change.clone();
            let generation = self.workspace_generation;
            let (cols, rows) = (change.cols, change.rows);
            let bridge = bridge.clone();
            self.main_terminal_resize_inflight.push(handle.clone());
            cx.spawn(async move |view, cx| {
                let result = cx.background_spawn(async move {
                    bridge.resize_terminal(&handle, cols, rows)
                }).await;
                view.update(cx, |view, cx| {
                    view.finish_main_terminal_resize(&target.handle);
                    view.terminal_auto_resize.observe(view.terminal_viewport_observations.borrow().clone(), Instant::now());
                    if view.workspace_generation != generation
                        || view.host_tab_is_detached(&target)
                        || !view.terminals.context_target_is_live(&target)
                        || !view.terminal_auto_resize.can_apply_response(&requested)
                    {
                        return;
                    }
                    match result {
                        Ok(outcome) if outcome.may_update_preview() => {
                            // Resize was applied (or legacy Host did not
                            // report disposition). Keep local preview in sync.
                            if view.terminals.apply_host_accepted_viewport(&target, cols, rows) {
                                cx.notify();
                            }
                        }
                        Ok(TerminalResizeOutcome::Deferred) => {
                            // The phone owns the PTY: keep its actual grid,
                            // which follows ConPTY resize notifications.
                            view.terminals.status = format!(
                                "Host deferred {cols}×{rows}: mobile client controls this Terminal"
                            );
                            cx.notify();
                        }
                        Ok(_) => {}
                        Err(error) => {
                            view.terminals.status = format!(
                                "Auto Resize {cols}×{rows} refused (no repeated retries until size changes): {error}"
                            );
                            cx.notify();
                        }
                    }
                }).ok();
            }).detach();
        }
    }

    fn observe_auto_terminal_viewports(&mut self) {
        self.terminal_auto_resize.observe(
            self.terminal_viewport_observations.borrow().clone(),
            Instant::now(),
        );
    }

    /// Mouse selection is a bounded snapshot of primary VT screen rows;
    /// never forwards mouse/selection gestures to the running Host PTY.
    /// A mixed split owns one terminal surface per Pane; never choose the
    /// globally focused TerminalDock tab for a copy/selection in the other Pane.
    fn terminal_index_in_pane(&self, pane: PaneSlot) -> Option<usize> {
        if self.mixed_panes.has_secondary() || self.detached_host_window.is_some() {
            self.mixed_panes.active_in(pane).and_then(|id| match id {
                WorkbenchTabIdentity::Host(target) => self.terminals.index_for_context(target),
                _ => None,
            })
        } else if pane == PaneSlot::Primary {
            self.terminals.active_tab
        } else {
            self.terminal_panes
                .interactive_secondary_index(&self.terminals, None)
        }
    }

    fn is_legacy_terminal_preview(&self, pane: PaneSlot) -> bool {
        pane == PaneSlot::Secondary
            && !self.mixed_panes.has_secondary()
            && self.detached_host_window.is_none()
    }

    /// Every rendered preview callback captures its exact Host identity.
    /// The legacy focus swap or a recycled tab invalidates old hit regions.
    fn legacy_preview_target_is_current(&self, target: &TerminalTabContextTarget) -> bool {
        self.center_view == CenterView::Terminal
            && !self.mixed_panes.has_secondary()
            && self.detached_host_window.is_none()
            && self
                .terminal_panes
                .interactive_secondary_index(&self.terminals, Some(target))
                .is_some()
    }

    fn legacy_preview_frame_is_current(
        &self,
        target: &TerminalTabContextTarget,
        dimensions: (u16, u16),
    ) -> bool {
        self.legacy_preview_target_is_current(target)
            && self
                .terminals
                .index_for_context(target)
                .and_then(|i| self.terminals.tabs.get(i))
                .is_some_and(|tab| tab.screen.dimensions() == dimensions)
    }

    fn finish_legacy_preview_gesture(
        &mut self,
        target: &TerminalTabContextTarget,
        cx: &mut Context<Self>,
    ) {
        if self.legacy_preview_target_is_current(target)
            && self
                .terminal_line_selection
                .as_ref()
                .is_some_and(|s| s.belongs_to_target(target))
        {
            self.finish_terminal_line_selection(cx);
        }
    }

    fn terminal_pointer_down(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        clicks: usize,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.terminal_pointer_press(
            pane,
            sample,
            clicks,
            modifiers,
            TerminalPointerButton::Left,
            cx,
        );
    }

    fn terminal_pointer_press(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        clicks: usize,
        modifiers: gpui::Modifiers,
        button: TerminalPointerButton,
        cx: &mut Context<Self>,
    ) -> bool {
        if button == TerminalPointerButton::Left
            && self.press_terminal_link(pane, &sample, modifiers)
        {
            return true;
        }
        self.terminal_drag_edge_pane = None;
        if let Some(selection) = self.terminal_line_selection.as_mut() {
            selection.clear_drag_edge();
        }
        // GPUI supplies one pressed button per motion; don't replace a live
        // capture with a second button and leave the TUI's first one stuck.
        let stale = self
            .terminal_pointer_capture
            .as_ref()
            .is_some_and(|(_, capture)| {
                self.terminals
                    .index_for_context(&capture.target)
                    .and_then(|i| self.terminals.tabs.get(i))
                    .is_none_or(|tab| !capture.matches_screen(&capture.target, &tab.screen))
                    || !self.terminals.observed_screen_ready(&capture.target)
            });
        if stale {
            self.terminal_pointer_capture = None;
        }
        if self.terminal_pointer_capture.is_some() {
            return true;
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return false;
        };
        let Some(target) = self.terminals.context_target_at(index) else {
            return false;
        };
        let Some(tab) = self.terminals.tabs.get(index) else {
            return false;
        };
        let route = if self.is_legacy_terminal_preview(pane) {
            terminal_preview_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::ButtonPress(button),
                modifiers.control,
                modifiers.alt,
                true,
            )
        } else {
            terminal_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::ButtonPress(button),
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                true,
            )
        };
        match route {
            TerminalPointerRoute::Local if button == TerminalPointerButton::Left => {
                if clicks == 2 {
                    self.begin_terminal_word_selection_for_pane(
                        pane,
                        usize::from(sample.row),
                        sample.column,
                        cx,
                    );
                } else if clicks >= 3 {
                    self.terminal_line_selection = TerminalLineSelection::begin_line(
                        target,
                        &tab.screen,
                        usize::from(sample.row),
                    );
                    cx.notify();
                } else {
                    self.terminal_line_selection = TerminalLineSelection::begin_pointer(
                        target,
                        &tab.screen,
                        usize::from(sample.row),
                        sample.column,
                        modifiers.alt,
                    );
                    cx.notify();
                }
                true
            }
            TerminalPointerRoute::Local => false,
            TerminalPointerRoute::Report(payload) => {
                self.terminal_line_selection = None;
                let epoch = tab.screen.ghostty_input_epoch();
                if let Some(epoch) = epoch.filter(|_| {
                    self.terminals.active_tab == Some(index)
                        && self.terminals.observed_screen_ready(&target)
                        && self.terminal_key_queue.len() < 512
                        && self
                            .terminal_key_queue
                            .iter()
                            .map(String::len)
                            .sum::<usize>()
                            + payload.len()
                            <= 4096
                }) {
                    if self.enqueue_terminal_text_for_pane(pane, payload, cx) {
                        self.terminal_pointer_capture = Some((
                            pane,
                            TerminalPointerCapture {
                                target,
                                epoch,
                                sample,
                                button,
                                control: modifiers.control,
                                alt: modifiers.alt,
                            },
                        ));
                    }
                }
                cx.notify();
                true
            }
            TerminalPointerRoute::Consumed | TerminalPointerRoute::Unsupported => {
                self.terminal_line_selection = None;
                if matches!(route, TerminalPointerRoute::Unsupported) {
                    self.terminals.status =
                        "Terminal mouse protocol cannot be sent through UTF-8 input".into();
                }
                cx.notify();
                true
            }
        }
    }

    fn terminal_pointer_move(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        button: Option<TerminalPointerButton>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.hover_terminal_link(pane, &sample, button.is_some(), cx);
        self.terminal_drag_edge_pane = None;
        if let Some(selection) = self.terminal_line_selection.as_mut() {
            selection.clear_drag_edge();
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return;
        };
        let Some(target) = self.terminals.context_target_at(index) else {
            return;
        };
        let Some(tab) = self.terminals.tabs.get(index) else {
            return;
        };
        if let Some((origin, capture)) = self.terminal_pointer_capture.as_mut() {
            if *origin != pane
                || !capture.matches_screen(&target, &tab.screen)
                || button != Some(capture.button)
            {
                return;
            }
            capture.sample = sample;
            let route = terminal_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::ButtonMotion(capture.button),
                false,
                capture.control,
                capture.alt,
                true,
            );
            if let TerminalPointerRoute::Report(payload) = route {
                if self.terminals.active_tab == Some(index)
                    && self.terminals.observed_screen_ready(&target)
                {
                    self.enqueue_terminal_text_for_pane(pane, payload, cx);
                }
            }
        } else if button == Some(TerminalPointerButton::Left) {
            if let Some(selection) = self.terminal_line_selection.as_mut() {
                let changed = selection.extend_pointer(
                    &target,
                    &tab.screen,
                    usize::from(sample.row),
                    sample.column,
                );
                if selection.update_drag_edge(&target, &tab.screen, sample) {
                    self.terminal_drag_edge_pane = Some(pane);
                    self.terminal_drag_edge_clock.arm(
                        cx,
                        |view| &mut view.terminal_drag_edge_clock,
                        Self::tick_terminal_drag_edge,
                    );
                }
                if changed {
                    cx.notify();
                }
            }
        } else if button.is_none()
            && !self
                .terminal_line_selection
                .as_ref()
                .is_some_and(|s| s.is_dragging())
            && self.terminals.active_tab == Some(index)
            && self.terminals.observed_screen_ready(&target)
        {
            if let TerminalPointerRoute::Report(payload) = terminal_pointer_route(
                &tab.screen,
                sample,
                TerminalPointerAction::Motion,
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                false,
            ) {
                self.enqueue_terminal_text_for_pane(pane, payload, cx);
            }
        }
    }

    fn tick_terminal_drag_edge(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.terminal_drag_edge_pane else {
            return false;
        };
        let result = (|| {
            if self.center_view != CenterView::Terminal || self.terminal_pointer_capture.is_some() {
                return None;
            }
            let index = self.terminal_index_in_pane(pane)?;
            let target = self.terminals.context_target_at(index)?;
            let tab = self.terminals.tabs.get_mut(index)?;
            let selection = self.terminal_line_selection.as_mut()?;
            Some(selection.tick_drag_edge(&target, &mut tab.screen))
        })()
        .unwrap_or(false);
        if result {
            cx.notify();
        } else {
            self.terminal_drag_edge_pane = None;
        }
        result
    }

    fn terminal_pointer_wheel(
        &mut self,
        pane: PaneSlot,
        sample: TerminalPointerSample,
        lines: i32,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        if lines == 0 {
            return false;
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return false;
        };
        let Some(target) = self.terminals.context_target_at(index) else {
            return false;
        };
        let Some(tab) = self.terminals.tabs.get(index) else {
            return false;
        };
        let action = if lines > 0 {
            TerminalPointerAction::WheelUp
        } else {
            TerminalPointerAction::WheelDown
        };
        let route = if self.is_legacy_terminal_preview(pane) {
            terminal_preview_pointer_route(
                &tab.screen,
                sample,
                action,
                modifiers.control,
                modifiers.alt,
                false,
            )
        } else {
            terminal_pointer_route(
                &tab.screen,
                sample,
                action,
                modifiers.shift,
                modifiers.control,
                modifiers.alt,
                self.terminal_pointer_capture.is_some(),
            )
        };
        match route {
            TerminalPointerRoute::Report(payload) => {
                if self.terminals.active_tab == Some(index)
                    && self.terminals.observed_screen_ready(&target)
                {
                    let repeat = self
                        .settings_extra_values
                        .get("terminal.tuiScrollSensitivity")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(1)
                        .clamp(1, 10);
                    self.enqueue_terminal_text_for_pane(pane, payload.repeat(repeat as usize), cx);
                }
                true
            }
            TerminalPointerRoute::Consumed | TerminalPointerRoute::Unsupported => true,
            TerminalPointerRoute::Local => {
                if tab.screen.alternate_screen() || self.terminal_pointer_capture.is_some() {
                    return false;
                }
                let tab = &mut self.terminals.tabs[index];
                if tab.screen.scroll_history_lines(lines) {
                    if let Some(selection) = self.terminal_line_selection.as_mut() {
                        selection.extend_pointer(
                            &target,
                            &tab.screen,
                            usize::from(sample.row),
                            sample.column,
                        );
                    }
                    cx.notify();
                }
                true
            }
        }
    }

    fn terminal_pointer_up(
        &mut self,
        pane: PaneSlot,
        sample: Option<TerminalPointerSample>,
        cx: &mut Context<Self>,
    ) {
        self.terminal_pointer_release(pane, sample, TerminalPointerButton::Left, cx);
    }

    fn terminal_pointer_release(
        &mut self,
        pane: PaneSlot,
        sample: Option<TerminalPointerSample>,
        button: TerminalPointerButton,
        cx: &mut Context<Self>,
    ) -> bool {
        if button == TerminalPointerButton::Left
            && self.release_terminal_link(pane, sample.as_ref(), cx)
        {
            return true;
        }
        if self
            .terminal_pointer_capture
            .as_ref()
            .is_some_and(|(origin, capture)| *origin == pane && capture.button == button)
        {
            let (_, capture) = self.terminal_pointer_capture.take().unwrap();
            if let Some(index) = self
                .terminal_index_in_pane(pane)
                .filter(|i| self.terminals.context_target_at(*i).as_ref() == Some(&capture.target))
            {
                let tab = &self.terminals.tabs[index];
                if self.terminals.active_tab == Some(index)
                    && self.terminals.observed_screen_ready(&capture.target)
                    && capture.matches_screen(&capture.target, &tab.screen)
                {
                    if let TerminalPointerRoute::Report(payload) = terminal_pointer_route(
                        &tab.screen,
                        sample.unwrap_or(capture.sample),
                        TerminalPointerAction::ButtonRelease(button),
                        false,
                        capture.control,
                        capture.alt,
                        false,
                    ) {
                        self.enqueue_terminal_text_for_pane(pane, payload, cx);
                    }
                }
            }
            return true;
        }
        if button != TerminalPointerButton::Left {
            return false;
        }
        // A mouse-up outside the original pane must not finish or copy a
        // different pane's selection. Its own mouse-up/out handler owns it.
        if let Some(selection) = self.terminal_line_selection.as_ref() {
            let matches = self
                .terminal_index_in_pane(pane)
                .and_then(|i| self.terminals.context_target_at(i))
                .is_some_and(|target| selection.belongs_to_target(&target));
            if !matches {
                return false;
            }
        }
        if let Some(sample) = sample {
            self.terminal_pointer_move(pane, sample, Some(button), gpui::Modifiers::default(), cx);
        }
        self.finish_terminal_line_selection(cx);
        true
    }

    fn begin_terminal_line_selection(&mut self, row: usize, cx: &mut Context<Self>) {
        self.begin_terminal_line_selection_for_pane(PaneSlot::Primary, row, cx);
    }

    fn begin_terminal_line_selection_for_pane(
        &mut self,
        pane: PaneSlot,
        row: usize,
        cx: &mut Context<Self>,
    ) {
        let index = self.terminal_index_in_pane(pane);
        let Some((target, tab)) = index.and_then(|i| {
            self.terminals
                .context_target_at(i)
                .zip(self.terminals.tabs.get(i))
        }) else {
            self.terminal_line_selection = None;
            return;
        };
        self.terminal_line_selection =
            TerminalLineSelection::begin_on_screen(target, &tab.screen, row);
        cx.notify();
    }

    fn begin_terminal_word_selection_for_pane(
        &mut self,
        pane: PaneSlot,
        row: usize,
        column: u16,
        cx: &mut Context<Self>,
    ) {
        let selection = self.terminal_index_in_pane(pane).and_then(|index| {
            let target = self.terminals.context_target_at(index)?;
            let tab = self.terminals.tabs.get(index)?;
            let separators = self
                .settings_extra_values
                .get("terminal.wordSeparators")
                .and_then(serde_json::Value::as_str);
            TerminalLineSelection::begin_word(target, &tab.screen, row, column, separators)
        });
        self.terminal_line_selection = selection;
        cx.notify();
    }

    fn finish_terminal_line_selection(&mut self, cx: &mut Context<Self>) {
        self.terminal_drag_edge_pane = None;
        let mut completed = false;
        let mut clear_plain_click = false;
        if let Some(selection) = self.terminal_line_selection.as_mut() {
            if selection.is_dragging() {
                selection.finish();
                if selection.has_explicit_selection() {
                    completed = true;
                } else {
                    clear_plain_click = true;
                }
            }
        }
        if clear_plain_click {
            self.terminal_line_selection = None;
            cx.notify();
            return;
        }
        if completed {
            // Same opt-in as Classic. Identity checks remain in
            // copy_terminal_text_for_pane, so a recycled Host handle cannot
            // leak an old selection into the OS clipboard.
            if self
                .settings_extra_values
                .get("terminal.clipboardOnSelect")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
            {
                // The selection can belong to either split Pane. Use the
                // exact Host identity instead of copying primary by default.
                let pane = self.terminal_line_selection.as_ref().and_then(|selection| {
                    [PaneSlot::Primary, PaneSlot::Secondary]
                        .into_iter()
                        .find(|pane| {
                            self.terminal_index_in_pane(*pane)
                                .and_then(|i| {
                                    self.terminals
                                        .context_target_at(i)
                                        .zip(self.terminals.tabs.get(i))
                                })
                                .is_some_and(|(target, tab)| {
                                    selection.copyable_text(&target, &tab.screen).is_some()
                                })
                        })
                });
                if let Some(pane) = pane {
                    self.copy_terminal_text_for_pane(pane, true, cx);
                }
            } else {
                cx.notify();
            }
        }
    }

    fn has_copyable_terminal_selection_for_pane(&self, pane: PaneSlot) -> bool {
        if self.terminals.view_mode != TerminalViewMode::Screen {
            return false;
        }
        self.terminal_index_in_pane(pane)
            .and_then(|i| {
                self.terminals
                    .context_target_at(i)
                    .zip(self.terminals.tabs.get(i))
            })
            .is_some_and(|(target, tab)| {
                self.terminal_line_selection
                    .as_ref()
                    .and_then(|selection| selection.copyable_text(&target, &tab.screen))
                    .is_some()
            })
    }

    fn copy_terminal_text_for_pane(
        &mut self,
        pane: PaneSlot,
        selected_only: bool,
        cx: &mut Context<Self>,
    ) {
        let index = self.terminal_index_in_pane(pane);
        let Some((target, tab)) = index.and_then(|i| {
            self.terminals
                .context_target_at(i)
                .zip(self.terminals.tabs.get(i))
        }) else {
            self.terminals.status = "No visible Host terminal in this Pane to copy".into();
            cx.notify();
            return;
        };
        let text = if let Some(selected) = self.terminal_line_selection.as_ref().and_then(|s| {
            (self.terminals.view_mode == TerminalViewMode::Screen)
                .then(|| s.copyable_text(&target, &tab.screen))
                .flatten()
        }) {
            selected
        } else if selected_only {
            self.terminals.status = "Select terminal text first to copy selection".into();
            cx.notify();
            return;
        } else if self.terminals.view_mode == TerminalViewMode::Screen {
            tab.screen.contents()
        } else {
            tab.transcript_page().text
        };
        if text.is_empty() {
            self.terminals.status = "No visible terminal text to copy".into();
        } else {
            let mut text = text;
            if text.len() > 128 * 1024 {
                let mut start = text.len() - 128 * 1024;
                while !text.is_char_boundary(start) {
                    start += 1;
                }
                text = text[start..].to_owned();
            }
            let bytes = text.len();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            self.terminals.status = format!("Copied {bytes} bytes of plain terminal text");
        }
        cx.notify();
    }

    /// Committed TextInput/IME text and raw control keys use the same
    /// identity-guarded, bounded Host queue. No duplicate local command bar.
    fn enqueue_terminal_text(&mut self, encoded: String, cx: &mut Context<Self>) -> bool {
        if self.center_view != CenterView::Terminal {
            return false;
        }
        let Some(tab) = self.terminals.active() else {
            return false;
        };
        if !tab.running {
            return false;
        }
        let Some(target) = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index))
        else {
            return false;
        };
        if self.host_tab_is_detached(&target) || !self.terminals.context_target_is_live(&target) {
            return false;
        }
        if encoded.is_empty() || self.terminal_is_mobile_driven(&target) {
            return false;
        }
        if self.terminal_key_queue.len() >= 512
            || self
                .terminal_key_queue
                .iter()
                .map(String::len)
                .sum::<usize>()
                + encoded.len()
                > 4096
        {
            self.terminals.status = "Terminal key queue full; stopped accepting input".into();
            cx.notify();
            return true;
        }
        if self.terminal_key_queue_target.as_ref() != Some(&target) {
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = Some(target);
        }
        self.terminal_key_queue.push_back(encoded);
        self.terminal_poll_cadence.record_input(Instant::now());
        self.flush_terminal_key_queue(cx);
        true
    }

    /// Native TextInput callbacks may be delayed until after focus has moved.
    /// The focused pane and globally active Host identity must still agree.
    fn enqueue_terminal_text_for_pane(
        &mut self,
        pane: PaneSlot,
        encoded: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.mixed_panes.has_secondary() {
            let Some(active_target) = self
                .terminals
                .active_tab
                .and_then(|index| self.terminals.context_target_at(index))
            else {
                return false;
            };
            if !self
                .mixed_panes
                .authorizes_terminal_input(pane, &active_target)
                || !self.terminals.context_target_is_live(&active_target)
            {
                return false;
            }
        } else if pane != PaneSlot::Primary {
            return false;
        }
        self.enqueue_terminal_text(encoded, cx)
    }

    /// Native IME callbacks are asynchronous. The pane and Host identity
    /// can remain selected even after actual OS keyboard focus moved into
    /// Explorer, Settings, or another app. Never forward those stale commits.
    fn enqueue_terminal_ime_text_for_pane(
        &mut self,
        pane: PaneSlot,
        input_has_os_focus: bool,
        encoded: String,
        cx: &mut Context<Self>,
    ) -> bool {
        if !input_has_os_focus {
            return false;
        }
        if self.mixed_panes.has_secondary() {
            let Some(active_target) = self
                .terminals
                .active_tab
                .and_then(|index| self.terminals.context_target_at(index))
            else {
                return false;
            };
            if !self.mixed_panes.authorizes_native_terminal_commit(
                pane,
                &active_target,
                input_has_os_focus,
            ) {
                return false;
            }
        }
        let sent = self.enqueue_terminal_text_for_pane(pane, encoded, cx);
        if sent {
            self.follow_terminal_input(pane);
        }
        sent
    }

    fn send_terminal_key(
        &mut self,
        pane: PaneSlot,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((target, encoded)) = self.terminal_index_in_pane(pane).and_then(|index| {
            let target = self.terminals.context_target_at(index)?;
            let encoded = encode_terminal_key_event_on_screen(
                &self.terminals.tabs.get(index)?.screen,
                &event.keystroke.key,
                event.keystroke.key_char.as_deref(),
                event.keystroke.modifiers.control,
                event.keystroke.modifiers.shift,
                event.keystroke.modifiers.alt,
                event.keystroke.modifiers.platform,
                event.is_held,
            )?;
            Some((target, encoded))
        }) else {
            return false;
        };
        let can_record = self.terminals.observed_screen_ready(&target)
            && self.terminal_key_queue.len() < 512
            && self
                .terminal_key_queue
                .iter()
                .map(String::len)
                .sum::<usize>()
                + encoded.payload.len()
                <= 4096;
        let sent = self.enqueue_terminal_text_for_pane(pane, encoded.payload, cx);
        if sent {
            self.follow_terminal_input(pane);
            if let Some(epoch) = encoded.release_epoch.filter(|_| can_record) {
                self.terminal_key_release_gate
                    .record(&target, epoch, &event.keystroke.key);
            }
            if let Some(ascii) = encoded.ascii_commit {
                let input = match pane {
                    PaneSlot::Primary => &self.terminal_input,
                    PaneSlot::Secondary => &self.secondary_terminal_input,
                };
                input.update(cx, |input, _| input.note_terminal_ascii_key(&ascii));
            }
        }
        sent
    }

    fn send_terminal_key_release(
        &mut self,
        pane: PaneSlot,
        event: &gpui::KeyUpEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let input = match pane {
            PaneSlot::Primary => &self.terminal_input,
            PaneSlot::Secondary => &self.secondary_terminal_input,
        };
        if !window.is_window_active()
            || !input.read(cx).focus_handle(cx).is_focused(window)
            || input.read(cx).composing()
        {
            self.terminal_key_release_gate.clear();
            return false;
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return false;
        };
        let Some(target) = self.terminals.context_target_at(index) else {
            return false;
        };
        let Some(tab) = self.terminals.tabs.get(index) else {
            return false;
        };
        let Some(epoch) = tab.screen.ghostty_input_epoch() else {
            self.terminal_key_release_gate.clear();
            return false;
        };
        if !self
            .terminal_key_release_gate
            .take(&target, epoch, &event.keystroke.key)
        {
            return false;
        }
        if self.terminals.active_tab != Some(index)
            || !self.terminals.observed_screen_ready(&target)
        {
            return true;
        }
        let mods = event.keystroke.modifiers;
        if let Some(payload) = encode_terminal_key_release_on_screen(
            &tab.screen,
            &event.keystroke.key,
            mods.control,
            mods.shift,
            mods.alt,
            mods.platform,
            epoch,
        ) {
            self.enqueue_terminal_text_for_pane(pane, payload, cx);
        }
        true
    }

    fn terminal_focus_changed(&mut self, pane: PaneSlot, focused: bool, cx: &mut Context<Self>) {
        self.terminal_key_release_gate.clear();
        if !focused && self.terminal_drag_edge_pane == Some(pane) {
            self.terminal_drag_edge_pane = None;
            if let Some(selection) = self.terminal_line_selection.as_mut() {
                selection.finish();
            }
        }
        if !focused {
            if let Some(button) = self
                .terminal_pointer_capture
                .as_ref()
                .filter(|(p, _)| *p == pane)
                .map(|(_, c)| c.button)
            {
                self.terminal_pointer_release(pane, None, button, cx);
            }
        }
        if focused {
            let Some(index) = self.terminal_index_in_pane(pane) else {
                return;
            };
            let Some(target) = self.terminals.context_target_at(index) else {
                return;
            };
            let Some(tab) = self.terminals.tabs.get(index) else {
                return;
            };
            let Some(epoch) = tab.screen.ghostty_input_epoch() else {
                return;
            };
            if self.terminals.active_tab != Some(index)
                || !self.terminals.observed_screen_ready(&target)
            {
                return;
            }
            if self
                .terminal_focus_lease
                .as_ref()
                .is_some_and(|(p, t, e)| *p == pane && t == &target && *e == epoch)
            {
                return;
            }
            if let Some(payload) = terminal_focus_payload(&tab.screen, true) {
                if self.enqueue_terminal_text_for_pane(pane, payload, cx) {
                    self.terminal_focus_lease = Some((pane, target, epoch));
                }
            }
        } else if self
            .terminal_focus_lease
            .as_ref()
            .is_some_and(|(p, _, _)| *p == pane)
        {
            let (_, target, epoch) = self.terminal_focus_lease.take().unwrap();
            let Some(index) = self.terminals.index_for_context(&target) else {
                return;
            };
            let Some(tab) = self.terminals.tabs.get(index) else {
                return;
            };
            if self.terminals.active_tab != Some(index)
                || !self.terminals.observed_screen_ready(&target)
                || tab.screen.ghostty_input_epoch() != Some(epoch)
            {
                return;
            }
            if let Some(payload) = terminal_focus_payload(&tab.screen, false) {
                self.enqueue_terminal_text_for_pane(pane, payload, cx);
            }
        }
    }

    /// Do not let both native pane surfaces forward keys via the shared
    /// TerminalDock active index. The clicked/focused pane must still own
    /// the exact authenticated Host tab at dispatch time.
    /// The Native VT owns the scrollback viewport; a full-screen TUI on
    /// Alacritty's alternate screen keeps receiving its own PageUp/PageDown.
    fn scroll_native_terminal_page(
        &mut self,
        pane: PaneSlot,
        toward_older: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.terminals.view_mode != TerminalViewMode::Screen {
            return false;
        }
        let Some(index) = self.terminal_index_in_pane(pane) else {
            return false;
        };
        let Some(tab) = self.terminals.tabs.get_mut(index) else {
            return false;
        };
        if tab.screen.alternate_screen() {
            return false;
        }
        let changed = tab.screen.scroll_history_page(toward_older);
        let offset = tab.screen.scrollback_offset();
        if changed {
            self.terminals.status = if offset == 0 {
                "Terminal returned to live output".to_owned()
            } else {
                format!("Terminal viewing history: {offset} lines above live output")
            };
            cx.notify();
        }
        true
    }

    fn send_terminal_key_for_pane(
        &mut self,
        pane: PaneSlot,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let pane_is_live = if self.mixed_panes.has_secondary() {
            let Some(target) = self.mixed_panes.focused_host_target_for_input(pane) else {
                return false;
            };
            let Some(index) = self.terminals.index_for_context(target) else {
                return false;
            };
            if Some(index) != self.terminals.active_tab {
                return false;
            }
            self.terminals.context_target_is_live(target)
        } else if pane != PaneSlot::Primary {
            return false;
        } else {
            self.terminal_index_in_pane(pane)
                .and_then(|i| self.terminals.context_target_at(i))
                .is_some_and(|target| self.terminals.context_target_is_live(&target))
        };
        // The focused Native IME sink owns provisional Zhuyin text.
        // Both panes must block raw PTY keys and clipboard shortcuts while
        // candidate selection is composing; committed text comes through TSF.
        let composing = match pane {
            PaneSlot::Primary => self.terminal_input.read(cx).composing(),
            PaneSlot::Secondary => self.secondary_terminal_input.read(cx).composing(),
        };
        if !composing
            && is_terminal_selection_copy_shortcut(
                &event.keystroke.key,
                event.keystroke.modifiers.control,
                event.keystroke.modifiers.shift,
                event.keystroke.modifiers.alt,
                event.keystroke.modifiers.platform,
            )
            && self.has_copyable_terminal_selection_for_pane(pane)
        {
            self.copy_terminal_text_for_pane(pane, true, cx);
            self.terminal_line_selection = None;
            cx.notify();
            return true;
        }
        if !composing
            && is_terminal_select_all_shortcut(
                &event.keystroke.key,
                event.keystroke.modifiers.control,
                event.keystroke.modifiers.shift,
                event.keystroke.modifiers.alt,
                event.keystroke.modifiers.platform,
            )
            && self.select_all_terminal_text(pane, cx)
        {
            return true;
        }
        if !composing
            && !win_ime::focused_native_text_mode()
            && event.keystroke.modifiers.shift
            && !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && !event.keystroke.modifiers.platform
            && matches!(event.keystroke.key.as_str(), "pageup" | "pagedown")
            && self.scroll_native_terminal_page(pane, event.keystroke.key == "pageup", cx)
        {
            return true;
        }
        match terminal_key_dispatch(
            &event.keystroke.key,
            event.keystroke.key_char.as_deref(),
            event.keystroke.modifiers.control,
            event.keystroke.modifiers.shift,
            event.keystroke.modifiers.alt,
            event.keystroke.modifiers.platform,
            composing,
            win_ime::focused_native_text_mode(),
        ) {
            TerminalKeyDispatch::Composing => return true,
            TerminalKeyDispatch::NativeText => return false,
            TerminalKeyDispatch::Clipboard(TerminalClipboardShortcut::Copy) => {
                self.copy_terminal_text_for_pane(pane, true, cx);
                return true;
            }
            TerminalKeyDispatch::Clipboard(TerminalClipboardShortcut::Paste) => {
                if !pane_is_live {
                    return false;
                }
                self.paste_clipboard_into_terminal_pane(pane, cx);
                return true;
            }
            TerminalKeyDispatch::Pty => {}
        }
        if !pane_is_live {
            return false;
        }
        if self.terminal_line_selection.take().is_some() {
            cx.notify();
        }
        self.send_terminal_key(pane, event, cx)
    }

    fn flush_terminal_key_queue(&mut self, cx: &mut Context<Self>) {
        if self.terminal_key_sending || self.terminal_key_queue.is_empty() {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "Cannot send raw terminal keys without CLI".into();
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = None;
            cx.notify();
            return;
        };
        let Some(tab) = self.terminals.active() else {
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = None;
            return;
        };
        let active_target = self
            .terminals
            .active_tab
            .and_then(|index| self.terminals.context_target_at(index));
        if !tab.running
            || !active_target.as_ref().is_some_and(|target| {
                !self.host_tab_is_detached(target)
                    && !self.terminal_is_mobile_driven(target)
                    && self.terminals.context_target_is_live(target)
            })
            || self.terminal_key_queue_target.as_ref() != active_target.as_ref()
        {
            self.terminal_key_queue.clear();
            self.terminal_key_queue_target = None;
            return;
        }
        let handle = tab.handle.clone();
        let workspace_id = tab.workspace_id.clone();
        let tab_id = tab.tab_id.clone();
        let sent_target = active_target.expect("live active terminal target exists");
        let generation = self.workspace_generation;
        let mut text = String::new();
        for _ in 0..self.terminal_key_queue.len().min(64) {
            let Some(next) = self.terminal_key_queue.front() else {
                break;
            };
            if text.len() + next.len() > 4096 {
                break;
            }
            text.push_str(&self.terminal_key_queue.pop_front().unwrap());
        }
        if text.is_empty() {
            return;
        }
        // Native's authenticated CLI stream is long-lived. Once this exact
        // Host tab is observed, raw input never needs per-key CLI spawn.
        let stream_result = self.terminal_stream.as_mut().and_then(|stream| {
            if stream.is_observing(&handle, &workspace_id, &tab_id) {
                Some(stream.write_observed(&handle, &workspace_id, &tab_id, text.as_bytes()))
            } else {
                None
            }
        });
        match stream_result {
            Some(true) => {
                self.terminal_key_sending = false;
                cx.notify();
                return;
            }
            Some(false) => {
                // Keep byte/keystroke ordering when the bounded private IPC
                // pipe is saturated; never race it with a new CLI process.
                self.terminal_key_queue.push_front(text);
                return;
            }
            None => {}
        }
        self.terminal_key_sending = true;
        cx.spawn(async move |view, cx| {
            let send_handle = handle.clone();
            let result = cx
                .background_spawn(async move { bridge.write_terminal(&send_handle, &text, false) })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.terminal_key_sending = false;
                let active_target = view
                    .terminals
                    .active_tab
                    .and_then(|index| view.terminals.context_target_at(index));
                let active_is_live = active_target
                    .as_ref()
                    .is_some_and(|target| view.terminals.context_target_is_live(target));
                let reply_is_for_active = active_target.as_ref() == Some(&sent_target);
                if raw_key_reply_may_drain(
                    &sent_target,
                    view.terminal_key_queue_target.as_ref(),
                    active_target.as_ref(),
                    active_is_live,
                    result.is_ok(),
                ) {
                    // A's late completion must let B's queued keys continue.
                    view.flush_terminal_key_queue(cx);
                } else {
                    view.terminal_key_queue.clear();
                    view.terminal_key_queue_target = None;
                    if reply_is_for_active {
                        if let Err(error) = result {
                            view.terminals.status =
                                format!("Raw terminal key send failed: {error}");
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh_terminal_output(&mut self, cx: &mut Context<Self>) {
        if self.terminal_read_loading.is_some() {
            return;
        }
        if let Some(tab) = self.terminals.active() {
            if tab.defer_stream_fallback()
                || self.terminal_stream.as_ref().is_some_and(|bridge| {
                    bridge.is_observing(&tab.handle, &tab.workspace_id, &tab.tab_id)
                })
            {
                return;
            }
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "CLI unavailable".into();
            cx.notify();
            return;
        };
        let Some(ticket) = self.terminals.active_ticket() else {
            return;
        };
        let handle = ticket.handle.clone();
        let cursor = ticket.cursor;
        let max_bytes = ticket.max_bytes;
        let generation = self.workspace_generation;
        self.terminal_read_loading = Some(handle.clone());
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.read_terminal_bounded(&handle, cursor, max_bytes)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.terminals.workspace_generation() != generation {
                    return;
                }
                view.terminal_read_loading = None;
                let mut needs_repaint = false;
                match result {
                    Ok(chunk) => {
                        if view.terminals.active_ticket().as_ref() == Some(&ticket) {
                            // Successful reads with no new output still
                            // reset previous failure backoff.
                            view.terminal_poll.reset();
                        }
                        let had_output = !chunk.text.is_empty();
                        if view
                            .terminals
                            .apply_workspace_read(generation, &ticket, chunk)
                        {
                            if had_output {
                                view.terminal_poll_cadence.record_activity(Instant::now());
                            }
                            needs_repaint = true;
                        }
                    }
                    Err(error) => {
                        if view.terminals.active_ticket().as_ref() == Some(&ticket) {
                            view.terminal_poll.failed();
                            view.terminals.status = format!("Terminal read failed: {error}");
                            needs_repaint = true;
                        }
                    }
                }
                // Empty read responses are common; painting the entire
                // Workbench at each idle poll was needless UI thread work.
                if needs_repaint {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn valid_editor_layout_key(relative: &Path) -> bool {
        relative.components().next().is_some()
            && relative
                .components()
                .all(|component| matches!(component, Component::Normal(_)))
    }

    /// File-backed tabs use checked workspace-relative paths. Unsaved scratch
    /// tabs use a bounded opaque EditorDraftStore recovery ID; the layout
    /// contains no raw scratch text or Host/PTy identity.
    fn editor_layout_keys(&self, cx: &Context<Self>) -> Vec<(WorkbenchTabIdentity, String)> {
        let mut keys = Vec::new();
        for editor in self.all_editor_owners() {
            for (instance, path) in editor.read(cx).file_backed_tab_instances() {
                let key = match path.strip_prefix(self.model.root()) {
                    Ok(relative) => Self::valid_editor_layout_key(relative)
                        .then(|| relative.to_string_lossy().into_owned()),
                    Err(_) => outside_layout_key(&path),
                };
                if let Some(key) = key {
                    keys.push((
                        WorkbenchTabIdentity::Editor {
                            editor_epoch: self.editor_epoch,
                            instance,
                        },
                        key,
                    ));
                }
            }
            for (instance, scratch_id) in editor.read(cx).scratch_tab_instances() {
                if let Some(key) = scratch_layout_key(&scratch_id) {
                    keys.push((
                        WorkbenchTabIdentity::Editor {
                            editor_epoch: self.editor_epoch,
                            instance,
                        },
                        key,
                    ));
                }
            }
        }
        keys
    }

    fn load_mixed_pane_layout(&mut self, cx: &mut Context<Self>) {
        self.mixed_layout_restore = None;
        self.mixed_layout_read_only = false;
        let Some(store) = self.session_store.as_ref() else {
            return;
        };
        let result = store
            .workbench_layout_path(self.model.root())
            .and_then(|path| SavedWorkbenchLayoutV1::load_from_path(&path));
        match result {
            Ok(Some(saved)) => {
                if saved.axis == SavedWorkbenchAxis::Vertical
                    && self.mixed_panes.axis() != PaneAxis::Vertical
                {
                    self.mixed_panes.toggle_axis();
                }
                self.set_mcp_git_history_tab_open(saved.git_history_tab_open);
                self.git_graph_center_open = saved.git_history_tab_active;
                if saved.git_history_tab_open {
                    self.git_history_options.all_branches =
                        saved.git_history_tab_all_branches.unwrap_or(true);
                    self.git_history_options.favorites_only = saved.git_history_tab_favorites_only;
                    self.git_history_options.selected_ref =
                        saved.git_history_tab_selected_ref.clone();
                    self.git_history_options.merged_visibility = saved
                        .git_history_tab_merged_visibility
                        .as_deref()
                        .and_then(GitMergedBranchVisibility::from_key)
                        .unwrap_or_default();
                    self.git_history_options.merged_target_ref =
                        saved.git_history_tab_merged_target_ref.clone();
                }
                self.load_saved_working_diffs(&saved.git_diff_tabs);
                self.load_saved_commit_tabs(&saved.git_commit_tabs, cx);
                self.mixed_layout_restore = Some(saved);
            }
            Ok(None) => {}
            Err(error) => {
                // Do not overwrite a malformed or unknown-version snapshot.
                self.mixed_layout_read_only = true;
                eprintln!("Alera GPUI: mixed pane layout recovery kept: {error}");
            }
        }
    }

    fn kept_primary_preview_key(&self) -> Option<&str> {
        let preview = self.model.active_document()?;
        if preview.transient {
            return None;
        }
        preview.path.strip_prefix(self.model.root()).ok()?.to_str()
    }

    fn save_mixed_pane_layout(&mut self, cx: &Context<Self>) {
        // Do not overwrite saved Host/Editor pane assignments before the
        // first authenticated Host inventory restores their previews.
        if self.mixed_layout_read_only || self.mixed_layout_restore.is_some() {
            return;
        }
        let Some(store) = self.session_store.as_ref() else {
            return;
        };
        let Ok(path) = store.workbench_layout_path(self.model.root()) else {
            return;
        };
        let keys = self.editor_layout_keys(cx);
        let key_for = |identity: &WorkbenchTabIdentity| {
            keys.iter()
                .find(|(id, _)| id == identity)
                .map(|(_, key)| key.clone())
        };
        let pane_keys = |slot: PaneSlot| {
            self.mixed_panes
                .tabs_in(slot)
                .iter()
                .filter_map(&key_for)
                .collect::<Vec<_>>()
        };
        let host_for = |id: &WorkbenchTabIdentity| match id {
            WorkbenchTabIdentity::Host(target) => Some(SavedWorkbenchHostTab::new(
                target.handle.clone(),
                target.workspace_id(),
                target.tab_id(),
            )),
            _ => None,
        };
        let host_keys = |slot: PaneSlot| {
            self.strip_host_targets(slot)
                .into_iter()
                .filter_map(|target| host_for(&WorkbenchTabIdentity::Host(target)))
                .collect::<Vec<_>>()
        };
        let web_preview_for = |id: &WorkbenchTabIdentity| match id {
            WorkbenchTabIdentity::WebPreview(tab_id) => Some(tab_id.clone()),
            _ => None,
        };
        let web_preview_keys = |slot: PaneSlot| {
            self.mixed_panes
                .tabs_in(slot)
                .iter()
                .filter_map(&web_preview_for)
                .collect::<Vec<_>>()
        };
        // Independent windows are transient presentation, not a new
        // persistence format. Recover their files/drafts docked after restart.
        let mut primary_editors = pane_keys(PaneSlot::Primary);
        let mut secondary_editors = pane_keys(PaneSlot::Secondary);
        let mut pinned_editors = self
            .mixed_tabs
            .pinned()
            .iter()
            .filter_map(&key_for)
            .collect::<Vec<_>>();
        if let Some(entry) = self.detached_editor_window.as_ref() {
            if let Some(key) = key_for(&entry.placement.identity()) {
                let destination = self
                    .detached_editor_return_destination(cx)
                    .unwrap_or(PaneSlot::Primary);
                let keys = if destination == PaneSlot::Primary {
                    &mut primary_editors
                } else {
                    &mut secondary_editors
                };
                if !keys.contains(&key) {
                    keys.push(key.clone());
                }
                if entry.placement.pinned && !pinned_editors.contains(&key) {
                    pinned_editors.push(key);
                }
            }
        }
        let saved = SavedWorkbenchLayoutV1 {
            version: WORKBENCH_LAYOUT_VERSION,
            split_enabled: self.mixed_panes.has_secondary() || !secondary_editors.is_empty(),
            axis: if self.mixed_panes.axis() == PaneAxis::Horizontal {
                SavedWorkbenchAxis::Horizontal
            } else {
                SavedWorkbenchAxis::Vertical
            },
            secondary_first: self.mixed_panes.secondary_first(),
            focused_pane: if self.mixed_panes.focused_pane() == PaneSlot::Primary {
                SavedWorkbenchPane::Primary
            } else {
                SavedWorkbenchPane::Secondary
            },
            primary_editors,
            secondary_editors,
            primary_active_editor: self
                .mixed_panes
                .active_in(PaneSlot::Primary)
                .and_then(&key_for),
            secondary_active_editor: self
                .mixed_panes
                .active_in(PaneSlot::Secondary)
                .and_then(&key_for),
            pinned_editors,
            preview_editors: self
                .mixed_tabs
                .entries()
                .iter()
                .map(|tab| &tab.identity)
                .filter(|id| self.is_preview_tab(id))
                .filter_map(&key_for)
                .collect(),
            pinned_hosts: self
                .mixed_tabs
                .pinned()
                .iter()
                .filter_map(&host_for)
                .collect(),
            primary_hosts: host_keys(PaneSlot::Primary),
            secondary_hosts: host_keys(PaneSlot::Secondary),
            primary_active_host: self
                .mixed_panes
                .active_in(PaneSlot::Primary)
                .and_then(&host_for),
            secondary_active_host: self
                .mixed_panes
                .active_in(PaneSlot::Secondary)
                .and_then(&host_for),
            primary_web_previews: web_preview_keys(PaneSlot::Primary),
            secondary_web_previews: web_preview_keys(PaneSlot::Secondary),
            pinned_web_previews: self
                .mixed_tabs
                .pinned()
                .iter()
                .filter_map(&web_preview_for)
                .collect(),
            primary_active_web_preview: self
                .mixed_panes
                .active_in(PaneSlot::Primary)
                .and_then(&web_preview_for),
            secondary_active_web_preview: self
                .mixed_panes
                .active_in(PaneSlot::Secondary)
                .and_then(&web_preview_for),
            primary_kept_preview: (self.mixed_panes.has_secondary()
                && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
                && self.exposed_legacy_preview_ticket().is_some())
            .then(|| self.kept_primary_preview_key().map(str::to_owned))
            .flatten(),
            git_history_tab_open: self.git_history_tab_open,
            git_history_tab_secondary: self
                .mixed_panes
                .tabs_in(PaneSlot::Secondary)
                .contains(&WorkbenchTabIdentity::GitHistory),
            git_history_tab_pinned: self.mixed_tabs.is_pinned(&WorkbenchTabIdentity::GitHistory),
            git_history_tab_active: self.git_graph_center_open,
            git_history_tab_all_branches: self
                .git_history_tab_open
                .then_some(self.git_history_options.all_branches),
            git_history_tab_favorites_only: self.git_history_options.favorites_only,
            git_history_tab_selected_ref: self.git_history_options.selected_ref.clone(),
            git_history_tab_merged_visibility: (self.git_history_options.merged_visibility
                != GitMergedBranchVisibility::ShowAll)
                .then(|| self.git_history_options.merged_visibility.key().to_owned()),
            git_history_tab_merged_target_ref: self.git_history_options.merged_target_ref.clone(),
            git_diff_tabs: self.saved_working_diffs(),
            git_commit_tabs: self.saved_commit_tabs(),
        };
        if let Err(error) = saved.save_to_path(&path) {
            eprintln!("Alera GPUI: could not save mixed pane layout: {error}");
        } else {
            self.mixed_layout_restore = None;
        }
    }

    /// File-backed Editor recovery opens files and may trigger language
    /// services. Delaying it just past first paint avoids a large synchronous
    /// I/O batch before the Native window becomes interactive.
    ///
    /// A workspace switch invalidates this task; no stale file from another
    /// Worktree may be restored into the new one.
    fn restore_file_tabs_after_first_paint(&mut self, cx: &mut Context<Self>) {
        if self.mixed_layout_restore.is_none() {
            return;
        }
        self.startup_editor_restore_pending = true;
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    view.startup_editor_restore_pending = false;
                    return;
                }
                if view.mixed_layout_restore.is_none() {
                    view.startup_editor_restore_pending = false;
                    return;
                }
                // Keep the pending guard set while files open. A nested strip
                // sync must not consume the saved layout before every buffer
                // exists. set_pinned ignores identities that are not in the
                // strip yet, so the layout is applied only after reconcile.
                view.restore_file_tabs_from_pane_layout(cx);
                view.startup_editor_restore_pending = false;
                view.sync_mixed_tabs(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Read the saved read-only preview after the window exists. File contents
    /// stay on a background thread. A workspace switch during the read keeps
    /// the on-disk snapshot and drops the late result.
    fn defer_preview_session_restore(&mut self, startup_started: Instant, cx: &mut Context<Self>) {
        let Some(store) = self.session_store.clone() else {
            trace_native_startup(startup_started, "preview_session_restored");
            return;
        };
        self.startup_preview_restore_pending = true;
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let restored = cx
                .background_executor()
                .spawn(async move {
                    let mut model = WorkbenchModel::session_restore_model(&root)
                        .map_err(|error| error.to_string())?;
                    store
                        .restore(&mut model)
                        .map_err(|error| error.to_string())?;
                    Ok(model)
                })
                .await;
            view.update(cx, |view, cx| {
                view.finish_deferred_preview_restore(generation, restored, startup_started, cx);
            })
            .ok();
        })
        .detach();
    }

    fn finish_deferred_preview_restore(
        &mut self,
        generation: u64,
        restored: Result<WorkbenchModel, String>,
        startup_started: Instant,
        cx: &mut Context<Self>,
    ) {
        if self.workspace_generation != generation || !self.startup_preview_restore_pending {
            self.startup_preview_restore_pending = false;
            trace_native_startup(startup_started, "preview_session_restored");
            return;
        }
        self.startup_preview_restore_pending = false;
        match restored {
            Ok(restored) => {
                if self.model.adopt_deferred_preview(restored) {
                    if let Some(store) = &self.session_store {
                        if let Err(error) = store.save(&self.model) {
                            eprintln!("Alera GPUI: cannot save preview session: {error}");
                        }
                    }
                }
            }
            Err(error) => {
                eprintln!("Alera GPUI: cannot restore preview session: {error}");
                self.model
                    .set_status(format!("Previous preview session unavailable: {error}"));
            }
        }
        if self
            .mixed_layout_restore
            .as_ref()
            .is_some_and(|saved| saved.primary_kept_preview.is_some())
        {
            self.apply_restored_mixed_panes(cx);
        }
        trace_native_startup(startup_started, "preview_session_restored");
        cx.notify();
    }

    /// Recover only files that are validated by the ordinary EditorTabs
    /// path guard. A saved relative key never authorizes reading outside
    /// this workspace and never restores a Host session.
    fn restore_file_tabs_from_pane_layout(&mut self, cx: &mut Context<Self>) {
        let Some(saved) = self.mixed_layout_restore.clone() else {
            return;
        };
        let root = self.model.root().to_path_buf();
        let mut restored = 0_usize;
        let mut restored_files = Vec::new();
        for key in saved
            .primary_editors
            .iter()
            .chain(saved.secondary_editors.iter())
            .take(MAX_EDITOR_TABS)
        {
            // Scratch draft documents were independently recovered by
            // EditorDraftStore. Their opaque layout keys are never paths
            // and must not trigger filesystem reads or duplicate buffers.
            if key.starts_with(SCRATCH_EDITOR_KEY_PREFIX) {
                continue;
            }
            if let Some(outside) = outside_path_from_layout_key(key) {
                let folder = alera_gpui_desktop::dropped_files::document_root(&root, outside);
                restored += usize::from(self.open_restored_file(&folder, outside, cx).is_ok());
                continue;
            }
            let relative = Path::new(key);
            if !Self::valid_editor_layout_key(relative) {
                eprintln!("Alera GPUI: refused unsafe persisted editor path");
                continue;
            }
            let path = root.join(relative);
            if self.open_restored_file(&root, &path, cx).is_ok() {
                restored += 1;
                restored_files.push(path);
            }
        }
        // A file restored into a real editor buffer is owned by that tab;
        // drop any read-only preview tab that would render as a duplicate.
        for path in restored_files {
            self.model.release_path(&path);
        }
        if restored > 0 {
            let desired = if saved.focused_pane == SavedWorkbenchPane::Secondary {
                saved
                    .secondary_active_editor
                    .as_ref()
                    .or(saved.primary_active_editor.as_ref())
            } else {
                saved
                    .primary_active_editor
                    .as_ref()
                    .or(saved.secondary_active_editor.as_ref())
            };
            if let Some((WorkbenchTabIdentity::Editor { instance, .. }, _)) = self
                .editor_layout_keys(cx)
                .into_iter()
                .find(|(_, key)| desired.is_some_and(|wanted| wanted == key))
            {
                if let Some(editor) = self.editor.clone() {
                    editor.update(cx, |editor, cx| {
                        editor.activate_tab_instance(instance, cx);
                    });
                }
            }
            self.center_view = CenterView::Editor;
            self.model.set_status(format!(
                "Restored {restored} editable file tab(s) into GPUI panes"
            ));
        }
    }

    fn apply_restored_mixed_panes(&mut self, cx: &mut Context<Self>) {
        if self.startup_editor_restore_pending {
            // Do not consume pane order before delayed file buffers exist.
            return;
        }
        let Some(saved) = self.mixed_layout_restore.take() else {
            return;
        };
        if self.startup_preview_restore_pending && saved.primary_kept_preview.is_some() {
            // A display hint cannot bring back a file. Wait for session
            // restoration to validate and recover that exact preview.
            self.mixed_layout_restore = Some(saved);
            return;
        }
        // The first render happens before the asynchronous authenticated Host
        // list. Wait for TerminalLayout to restore its preview identities;
        // otherwise this one-shot layout would discard secondary Host slots.
        if self.terminal_layout_restore.is_some()
            && (!saved.primary_hosts.is_empty() || !saved.secondary_hosts.is_empty())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        if self.web_preview_loading
            && (!saved.primary_web_previews.is_empty()
                || !saved.secondary_web_previews.is_empty()
                || saved.primary_active_web_preview.is_some()
                || saved.secondary_active_web_preview.is_some())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        if self.web_preview_error.is_some()
            && (!saved.primary_web_previews.is_empty()
                || !saved.secondary_web_previews.is_empty()
                || saved.primary_active_web_preview.is_some()
                || saved.secondary_active_web_preview.is_some())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        let keys = self.editor_layout_keys(cx);
        if keys.is_empty()
            && (!saved.primary_editors.is_empty() || !saved.secondary_editors.is_empty())
        {
            self.mixed_layout_restore = Some(saved);
            return;
        }
        for (id, key) in &keys {
            if saved.secondary_editors.contains(key) {
                self.transfer_editor_to_pane(id, PaneSlot::Secondary, cx);
            }
        }
        // Host hints can only reposition already-open tabs verified against
        // the current authenticated Host inventory. They cannot attach or
        // spawn terminals, nor can a recycled handle claim the old pane.
        if !self.terminals.session_list_is_stale() {
            self.mixed_panes.restore_live_host_positions(
                &saved.primary_hosts,
                &saved.secondary_hosts,
                &self.terminals.sessions,
            );
            self.mixed_panes
                .restore_host_order(PaneSlot::Primary, &saved.primary_hosts);
            self.mixed_panes
                .restore_host_order(PaneSlot::Secondary, &saved.secondary_hosts);
            self.mixed_tabs
                .restore_host_order(saved.primary_hosts.iter().chain(&saved.secondary_hosts));
        }
        for id in &saved.secondary_web_previews {
            if self.web_preview_record(id).is_some() {
                self.mixed_panes
                    .move_to(&WorkbenchTabIdentity::WebPreview(id.clone()), PaneSlot::Secondary);
            }
        }
        self.mixed_panes
            .restore_web_preview_order(PaneSlot::Primary, &saved.primary_web_previews);
        self.mixed_panes
            .restore_web_preview_order(PaneSlot::Secondary, &saved.secondary_web_previews);
        // Scratch drafts are discovered before file-backed Editors. Reorder
        // both the visible strip and the native Ctrl+Tab sequence only after
        // transferring the actual document owners to their saved panes.
        for (slot, saved_keys) in [
            (PaneSlot::Primary, &saved.primary_editors),
            (PaneSlot::Secondary, &saved.secondary_editors),
        ] {
            let desired = saved_keys
                .iter()
                .filter_map(|wanted| {
                    keys.iter()
                        .find(|(_, key)| key == wanted)
                        .map(|(id, _)| id.clone())
                })
                .collect::<Vec<_>>();
            self.mixed_panes.restore_editor_order(slot, &desired);
            let instances = desired
                .iter()
                .filter_map(|id| match id {
                    WorkbenchTabIdentity::Editor { instance, .. } => Some(*instance),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if let Some(owner) = self.editor_for_pane(slot) {
                owner.update(cx, |editor, cx| {
                    editor.restore_tab_order_by_instances(&instances, cx);
                });
            }
        }
        // Restore Editor pins only for tabs that actually exist in the
        // recovered NativeEditor instances.
        for (id, key) in &keys {
            if saved.pinned_editors.contains(key) {
                self.mixed_tabs.set_pinned(id, true);
            }
            if let (true, WorkbenchTabIdentity::Editor { instance, .. }) =
                (saved.preview_editors.contains(key), id)
            {
                self.preview_editors.insert(*instance);
            }
        }
        // A Host pin is only a display preference. Validate all three
        // identities against the currently authenticated and running Host
        // inventory before pinning an already-visible preview; never use a
        // saved hint to create or attach a PTY.
        if !self.terminals.session_list_is_stale() {
            for hint in &saved.pinned_hosts {
                let verified = self.terminals.sessions.iter().any(|session| {
                    session.running
                        && session.handle == hint.handle
                        && session.workspace_id == hint.workspace_id
                        && session.tab_id == hint.tab_id
                });
                if !verified {
                    continue;
                }
                let existing = self
                    .mixed_panes
                    .tabs_in(PaneSlot::Primary)
                    .iter()
                    .chain(self.mixed_panes.tabs_in(PaneSlot::Secondary).iter())
                    .find(|id| {
                        matches!(id, WorkbenchTabIdentity::Host(target)
                            if target.handle == hint.handle
                            && target.workspace_id() == hint.workspace_id
                            && target.tab_id() == hint.tab_id)
                    })
                    .cloned();
                if let Some(id) = existing {
                    self.mixed_tabs.set_pinned(&id, true);
                }
            }
        }
        for id in &saved.pinned_web_previews {
            let identity = WorkbenchTabIdentity::WebPreview(id.clone());
            if self.web_preview_record(id).is_some() && self.mixed_tabs.contains(&identity) {
                self.mixed_tabs.set_pinned(&identity, true);
            }
        }
        // Restore a view-only Git History tab after reconciling real Host/Editor
        // owners. Its saved identity cannot start a PTY or read editor buffers.
        if saved.git_history_tab_open {
            let graph = WorkbenchTabIdentity::GitHistory;
            if saved.git_history_tab_secondary && saved.split_enabled {
                self.mixed_panes.move_to(&graph, PaneSlot::Secondary);
            }
            if saved.git_history_tab_pinned {
                self.mixed_tabs.set_pinned(&graph, true);
            }
            self.git_history_open = true;
            if self.git_history.is_none() {
                self.refresh_git_history(cx);
            }
        }
        self.place_saved_working_diffs(&saved, false, cx);
        self.place_saved_commit_tabs(&saved, false, cx);
        for wanted in [
            saved.primary_active_editor.as_ref(),
            saved.secondary_active_editor.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some((id, _)) = keys.iter().find(|(_, key)| key == wanted) {
                if let WorkbenchTabIdentity::Editor { instance, .. } = id {
                    if let Some((_, owner)) = self.editor_for_instance(*instance, cx) {
                        owner.update(cx, |editor, cx| {
                            editor.activate_tab_instance(*instance, cx);
                        });
                    }
                }
                self.mixed_panes.activate(id);
            }
        }
        if !saved.split_enabled {
            self.unsplit_mixed_panes(cx);
        } else {
            // Apply visual order after the actual sibling has been restored.
            self.mixed_panes.set_secondary_first(saved.secondary_first);
            // Restore each pane's active Host (when it is still authenticated)
            // before the saved focused pane. No Host is created or attached.
            for (slot, wanted) in [
                (PaneSlot::Primary, saved.primary_active_host.as_ref()),
                (PaneSlot::Secondary, saved.secondary_active_host.as_ref()),
            ] {
                if let Some(wanted) = wanted {
                    if let Some(identity) = self
                        .mixed_panes
                        .tabs_in(slot)
                        .iter()
                        .find(|id| {
                            matches!(id, WorkbenchTabIdentity::Host(target)
                            if target.handle == wanted.handle
                            && target.workspace_id() == wanted.workspace_id
                            && target.tab_id() == wanted.tab_id
                            && self.terminals.context_target_is_live(target))
                        })
                        .cloned()
                    {
                        self.mixed_panes.activate(&identity);
                    }
                }
            }
            for (slot, wanted) in [
                (PaneSlot::Primary, saved.primary_active_web_preview.as_ref()),
                (PaneSlot::Secondary, saved.secondary_active_web_preview.as_ref()),
            ] {
                if let Some(wanted) = wanted {
                    let identity = WorkbenchTabIdentity::WebPreview(wanted.clone());
                    if self.web_preview_record(wanted).is_some()
                        && self.mixed_panes.tabs_in(slot).contains(&identity)
                    {
                        self.mixed_panes.activate(&identity);
                        self.mixed_tabs.select(&identity);
                    }
                }
            }
            if saved.focused_pane == SavedWorkbenchPane::Primary {
                self.mixed_panes.focus_pane(PaneSlot::Primary);
            } else {
                self.mixed_panes.focus_pane(PaneSlot::Secondary);
            }
        }
        if self.mixed_panes.has_secondary()
            && self.mixed_panes.tabs_in(PaneSlot::Primary).is_empty()
            && matches!(
                self.mixed_panes.active_in(PaneSlot::Secondary),
                Some(WorkbenchTabIdentity::Host(_))
            )
            && saved.owns_restored_primary_preview(self.kept_primary_preview_key())
        {
            self.explorer_preview_active = true;
            self.center_view = CenterView::Editor;
        }
        // Restore the focused Graph only after legacy Host/Editor active-tab
        // restoration, or those later activations can steal its saved pane.
        if saved.git_history_tab_open && saved.git_history_tab_active {
            let graph = WorkbenchTabIdentity::GitHistory;
            self.mixed_panes.activate(&graph);
            self.mixed_tabs.select(&graph);
            self.git_graph_center_open = true;
        }
        self.place_saved_working_diffs(&saved, true, cx);
        self.place_saved_commit_tabs(&saved, true, cx);
        self.save_mixed_pane_layout(cx);
    }

    /// Both Classic workbench panes use this same chip behavior. Only
    /// WorkbenchPaneLayout decides which pane renders an identity; this
    /// presentation never owns, clones or terminates Host PTYs or Editors.
    fn render_mixed_tab_chip(
        index: usize,
        tab: WorkbenchTab,
        pane: PaneSlot,
        selected: bool,
        pinned: bool,
        preview: bool,
        drag_generation: u64,
        host_sessions: &[TerminalSession],
        host_metadata: &HashMap<(String, String), HostTabPinSnapshot>,
        inventory_current: bool,
        show_task_summaries: bool,
        locale: UiLocale,
        open_place: &str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let secondary = pane == PaneSlot::Secondary;
        let (chip_id, focus_id, close_id) = if secondary {
            (
                "mixed-secondary-tab",
                "mixed-secondary-tab-focus",
                "mixed-secondary-tab-close",
            )
        } else {
            ("mixed-tab", "mixed-tab-focus", "mixed-tab-close")
        };
        let stopped_label = tab.stopped_label();
        // Classic tooltips describe the live Agent state in the selected
        // language; raw Host IDs are still available in Session details.
        let task =
            native_agent_context_ui::AgentTaskPresentation::from_context(if inventory_current {
                tab.verified_agent_session(host_sessions)
                    .and_then(|session| session.agent_context.as_ref())
            } else {
                None
            });
        let agent_state = tab
            .agent_state
            .map(|state| AgentVisualState::from_hook(state, tab.interrupted))
            .or_else(|| {
                let session = tab.verified_agent_session(host_sessions)?;
                AgentVisualState::for_session(session, inventory_current)
            });
        let agent_tooltip = if inventory_current {
            tab.verified_agent_brand(host_sessions).map(|agent_type| {
                let state = agent_state
                    .map(|state| state.tooltip(agent_type, locale))
                    .unwrap_or_else(|| {
                        native_agent_quota_ui::classic_agent_display_name(agent_type).to_owned()
                    });
                task.tooltip(&state, locale)
            })
        } else {
            None
        };
        // Only the exact, still-running Host identity may choose a brand.
        // Generic Terminal/Editor tabs retain their own icon; the separate
        // 6px Hook status dot and stopped label never move or get concealed.
        let tab_icon: gpui::AnyElement = if tab.kind == WorkbenchTabKind::GitHistory {
            icon(UiIcon::Graph, 12.0, if selected { TEXT } else { MUTED }).into_any_element()
        } else if matches!(
            tab.kind,
            WorkbenchTabKind::GitFileCompare | WorkbenchTabKind::GitConflictCompare
        ) {
            icon(UiIcon::FileCode, 12.0, if selected { TEXT } else { MUTED }).into_any_element()
        } else if matches!(
            tab.kind,
            WorkbenchTabKind::Editor | WorkbenchTabKind::MarkdownPreview
        ) {
            explorer_file_icon_element(
                &tab.title,
                false,
                false,
                12.0,
                if selected { TEXT } else { MUTED },
            )
            .into_any_element()
        } else if tab.kind == WorkbenchTabKind::WebPreview {
            icon(UiIcon::Globe, 12.0, if selected { TEXT } else { MUTED }).into_any_element()
        } else if let Some(agent_type) = tab.verified_agent_brand(host_sessions) {
            native_agent_quota_ui::quota_provider_icon(
                &agent_type.trim().to_ascii_lowercase(),
                12.0,
            )
        } else {
            icon(UiIcon::Terminal, 12.0, if selected { TEXT } else { MUTED }).into_any_element()
        };
        let mcp_indicator = if inventory_current {
            tab.verified_builtin_mcp_status(host_sessions)
                .map(|status| {
                    let label = match status {
                        "connected" => "MCP connected",
                        "awaiting_discovery" => "MCP awaiting discovery",
                        "disconnected" => "MCP disconnected",
                        "disabled" => "MCP disabled",
                        "unsupported" => "MCP unsupported",
                        "not_injected" => "MCP not registered",
                        _ => "MCP unavailable",
                    };
                    let color = match status {
                        "connected" => 0x47b879,
                        "awaiting_discovery" => 0xd6a74c,
                        "disconnected" | "not_injected" | "setting_unavailable" => 0xe07a73,
                        _ => MUTED,
                    };
                    (tr(locale, label).to_string(), color)
                })
        } else {
            None
        };
        let host_title_metadata = match &tab.identity {
            WorkbenchTabIdentity::Host(target) => host_metadata
                .get(&(target.workspace_id().to_owned(), target.tab_id().to_owned()))
                .filter(|snapshot| snapshot.matches_target(target)),
            _ => None,
        };
        let manual_title = host_title_metadata.is_some_and(|snapshot| snapshot.manual_title);
        let title_status = host_title_metadata
            .and_then(|snapshot| snapshot.title_generation.as_ref())
            .and_then(|generation| generation.status_label());
        let identity = tab.identity;
        let status_color = if tab.kind == WorkbenchTabKind::Agent && tab.running {
            agent_state.map(AgentVisualState::color)
        } else {
            None
        };
        let title = task.title(show_task_summaries && !manual_title, &tab.title);
        // The title has its own hover target. Show the same Agent state
        // tooltip there, rather than masking it with a title-only bubble.
        let is_agent_tooltip = agent_tooltip.is_some();
        let mut tab_tooltip_title = agent_tooltip
            .as_ref()
            .map(|tooltip| format!("{}\n{}", tab.title, tooltip))
            .unwrap_or_else(|| title.clone());
        if let Some(status) = title_status {
            tab_tooltip_title.push_str(&format!("\n{}", tr(locale, status)));
        }
        let outside = tab.outside_path.is_some();
        if let Some(path) = &tab.outside_path {
            tab_tooltip_title =
                format!("{}\n{}", path.display(), tr(locale, "Outside the project"));
        } else if !open_place.is_empty()
            && matches!(
                tab.kind,
                WorkbenchTabKind::Editor | WorkbenchTabKind::MarkdownPreview
            )
        {
            tab_tooltip_title.push_str(&format!("\n{open_place}"));
        }
        let outside_tooltip = tab_tooltip_title.clone();
        let for_click = identity.clone();
        let for_middle = identity.clone();
        let for_right = identity.clone();
        let for_close = identity.clone();
        let for_drop = identity.clone();
        let drag_caption = title.clone();
        native_components::tab_chip_shell((chip_id, index), selected)
            .child(
                div()
                    .id((focus_id, index))
                    .when(agent_tooltip.is_some(), |chip| {
                        let text = agent_tooltip.clone().unwrap_or_default();
                        chip.tooltip(move |window, cx| {
                            native_agent_context_ui::build_agent_tooltip(text.clone(), window, cx)
                        })
                    })
                    .min_w_0()
                    .max_w(px(210.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_color(rgb(if selected { TEXT } else { MUTED }))
                    .child(tab_icon)
                    // Classic reserves the 6px status slot even while idle;
                    // changing Agent states cannot shift the title or X.
                    .child(
                        div()
                            .w(px(TAB_ATTENTION_DOT_SIZE))
                            .h(px(TAB_ATTENTION_DOT_SIZE))
                            .when(status_color.is_some(), |dot| {
                                dot.rounded_full().bg(rgb(status_color.unwrap_or(MUTED)))
                            }),
                    )
                    .child(
                        div()
                            .id(("mixed-tab-title", index))
                            .min_w_0()
                            .max_w(px(if tab.kind == WorkbenchTabKind::Terminal {
                                92.0
                            } else {
                                180.0
                            }))
                            .truncate()
                            .text_sm()
                            .when(preview, |label| label.italic())
                            .tooltip(move |window, cx| {
                                if is_agent_tooltip {
                                    native_agent_context_ui::build_agent_tooltip(
                                        tab_tooltip_title.clone(),
                                        window,
                                        cx,
                                    )
                                } else {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        tab_tooltip_title.clone(),
                                    )
                                    .build(window, cx)
                                }
                            })
                            .child(title),
                    )
                    .when(mcp_indicator.is_some(), |entry| {
                        let (tooltip, color) = mcp_indicator.clone().unwrap_or_default();
                        entry.child(
                            div()
                                .id(("mixed-tab-mcp", index))
                                .text_xs()
                                .text_color(rgb(color))
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                                        .build(window, cx)
                                })
                                .child("MCP"),
                        )
                    })
                    .when(outside, |entry| {
                        entry.child(
                            div()
                                .id(("mixed-tab-outside", index))
                                .flex_shrink_0()
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        outside_tooltip.clone(),
                                    )
                                    .build(window, cx)
                                })
                                .child(icon(UiIcon::External, 12.0, MUTED)),
                        )
                    })
                    .when(tab.dirty, |entry| entry.child(div().text_xs().child("●")))
                    .when(pinned, |entry| entry.child(icon(UiIcon::Pin, 12.0, MUTED)))
                    .when(stopped_label.is_some(), |entry| {
                        entry.child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(stopped_label.unwrap_or("")),
                        )
                    })
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            this.focus_mixed_tab(&for_click, window, cx);
                            if event.click_count() >= 2 {
                                this.keep_preview_tab(&for_click, cx);
                            }
                        }),
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            this.request_close_mixed_tab(&for_middle, window, cx);
                        }),
                    )
                    .on_drag(
                        MixedTabDrag {
                            identity,
                            workspace_generation: drag_generation,
                        },
                        move |_, _, _, cx| {
                            cx.new(|_| TerminalTabDragPreview {
                                label: drag_caption.clone(),
                            })
                        },
                    )
                    .on_drop(cx.listener(move |this, drag: &MixedTabDrag, window, cx| {
                        this.reorder_mixed_tab(drag, &for_drop, window, cx);
                    }))
                    .context_menu(Self::kit_mixed_tab_context_menu(
                        cx.entity().downgrade(),
                        for_right,
                        secondary,
                        drag_generation,
                    )),
            )
            .child(
                tab_close_button((close_id, index), tr(locale, "Close tab")).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.request_close_mixed_tab(&for_close, window, cx);
                    },
                )),
            )
            .into_any_element()
    }

    /// Project both original state owners into one stable, mixed-order tab
    /// strip. The original editor buffers and Host PTYs remain authoritative.
    fn sync_mixed_tabs(&mut self, cx: &mut Context<Self>) {
        self.refresh_web_preview_tabs(false, cx);
        self.normalize_docked_terminal_selection();
        let mut observed = Vec::new();
        let mut preferred = None;
        // A stale Host inventory may retain the last VT preview, but must
        // never resurrect working/waiting/done Hook markers on a repaint.
        let inventory_current = !self.terminals.session_list_is_stale();
        for (index, tab) in self.terminals.tabs.iter().enumerate() {
            let Some(target) = self.terminals.context_target_at(index) else {
                continue;
            };
            if self.host_tab_is_detached(&target) {
                continue;
            }
            let title = self
                .host_title_snapshot(&target)
                .and_then(|snapshot| snapshot.title.as_deref())
                .unwrap_or(&tab.title)
                .to_owned();
            let identity = WorkbenchTabIdentity::Host(target);
            let agent_session = self.terminals.sessions.iter().find(|session| {
                session.handle == tab.handle
                    && session.workspace_id == tab.workspace_id
                    && session.tab_id == tab.tab_id
            });
            let is_agent = agent_session.is_some_and(|session| session.agent_type.is_some());
            observed.push(WorkbenchTab {
                outside_path: None,
                identity: identity.clone(),
                kind: if is_agent {
                    WorkbenchTabKind::Agent
                } else {
                    WorkbenchTabKind::Terminal
                },
                title,
                dirty: false,
                running: tab.running,
                agent_state: if is_agent && inventory_current && tab.running {
                    agent_session
                        .filter(|session| session.running)
                        .and_then(|session| session.agent_state)
                } else {
                    None
                },
                interrupted: is_agent
                    && inventory_current
                    && tab.running
                    && agent_session.is_some_and(|session| session.running && session.interrupted),
            });
            if self.center_view == CenterView::Terminal && self.terminals.active_tab == Some(index)
            {
                preferred = Some(identity);
            }
        }
        for slot in [PaneSlot::Primary, PaneSlot::Secondary] {
            if let Some(editor) = self.editor_for_pane(slot) {
                let editor = editor.read(cx);
                let active = editor.active_tab_instance();
                for (instance, label) in editor.tab_instances() {
                    let outside_path = editor
                        .file_path_for_instance(instance)
                        .filter(|path| !path.starts_with(self.model.root()))
                        .map(Path::to_path_buf);
                    let identity = WorkbenchTabIdentity::Editor {
                        editor_epoch: self.editor_epoch,
                        instance,
                    };
                    if self.center_view == CenterView::Editor
                        && self.mixed_panes.focused_pane() == slot
                        && active == Some(instance)
                    {
                        preferred = Some(identity.clone());
                    }
                    observed.push(WorkbenchTab {
                        outside_path,
                        identity,
                        kind: WorkbenchTabKind::Editor,
                        title: label.title,
                        dirty: label.dirty,
                        running: true,
                        agent_state: None,
                        interrupted: false,
                    });
                }
            }
        }
        if self.git_history_tab_open {
            observed.push(WorkbenchTab {
                outside_path: None,
                identity: WorkbenchTabIdentity::GitHistory,
                kind: WorkbenchTabKind::GitHistory,
                title: self
                    .git_history_options
                    .file_path
                    .as_deref()
                    .or(self.git_history_options.git_diff_root.as_deref())
                    .map(|path| {
                        tr(self.settings_menu_locale, "History: {file}")
                            .replace("{file}", path.rsplit('/').next().unwrap_or(path))
                    })
                    .unwrap_or_else(|| tr(self.settings_menu_locale, "Commit Graph")),
                dirty: false,
                running: true,
                agent_state: None,
                interrupted: false,
            });
            if self.git_graph_center_open {
                preferred = Some(WorkbenchTabIdentity::GitHistory);
            }
        }
        for tab in self.git_compare_tabs.entries() {
            observed.push(WorkbenchTab {
                outside_path: None,
                identity: WorkbenchTabIdentity::GitFileCompare(tab.instance),
                kind: WorkbenchTabKind::GitFileCompare,
                title: tab.title(),
                dirty: false,
                running: true,
                agent_state: None,
                interrupted: false,
            });
        }
        for tab in self.working_diffs.entries() {
            observed.push(WorkbenchTab {
                outside_path: None,
                identity: WorkbenchTabIdentity::GitWorkingDiff(tab.instance),
                kind: WorkbenchTabKind::GitFileCompare,
                title: tab.key.title(self.settings_menu_locale),
                dirty: false,
                running: true,
                agent_state: None,
                interrupted: false,
            });
        }
        for tab in &self.git_branch_range_tabs {
            observed.push(WorkbenchTab {
                outside_path: None,
                identity: WorkbenchTabIdentity::GitBranchCompare(tab.instance),
                kind: WorkbenchTabKind::GitFileCompare,
                title: tab.title(self.settings_menu_locale),
                dirty: false,
                running: true,
                agent_state: None,
                interrupted: false,
            });
        }
        observed.extend(self.markdown_previews.observed(cx));
        for record in self
            .web_preview_records
            .iter()
            .filter(|record| {
                record.kind == alera_core::web_preview::WEB_PREVIEW_TAB_KIND
                    && !self.detached_web_preview_window.as_ref().is_some_and(|entry| entry.placement.id == record.id)
            })
        {
            observed.push(WorkbenchTab {
                outside_path: None,
                identity: WorkbenchTabIdentity::WebPreview(record.id.clone()),
                kind: WorkbenchTabKind::WebPreview,
                title: if record.title.trim().is_empty() {
                    tr(self.settings_menu_locale, "Web Preview")
                } else {
                    record.title.clone()
                },
                dirty: false,
                running: true,
                agent_state: None,
                interrupted: false,
            });
        }
        for tab in self.pinned_conflict_tabs.entries() {
            observed.push(WorkbenchTab {
                outside_path: None,
                identity: WorkbenchTabIdentity::GitConflictCompare(tab.instance),
                kind: WorkbenchTabKind::GitConflictCompare,
                title: tab.title(),
                dirty: false,
                running: true,
                agent_state: None,
                interrupted: false,
            });
        }
        if let Some(instance) = self.active_git_compare_tab {
            if self.git_compare_tabs.get(instance).is_some() {
                preferred = Some(WorkbenchTabIdentity::GitFileCompare(instance));
            } else {
                self.active_git_compare_tab = None;
                self.active_branch_range_tab = None;
                self.active_working_diff = None;
                self.markdown_previews.active = None;
            }
        }
        if let Some(instance) = self.active_branch_range_tab {
            if self
                .git_branch_range_tabs
                .iter()
                .any(|tab| tab.instance == instance)
            {
                preferred = Some(WorkbenchTabIdentity::GitBranchCompare(instance));
            } else {
                self.active_branch_range_tab = None;
            }
        }
        if let Some(instance) = self.active_working_diff {
            if self.working_diffs.get(instance).is_some() {
                preferred = Some(WorkbenchTabIdentity::GitWorkingDiff(instance));
            } else {
                self.active_working_diff = None;
                self.markdown_previews.active = None;
            }
        }
        if let Some(preview) = self.markdown_previews.preferred() {
            preferred = Some(preview);
        }
        if let Some(instance) = self.active_pinned_conflict {
            if self.pinned_conflict_tabs.get(instance).is_some() {
                preferred = Some(WorkbenchTabIdentity::GitConflictCompare(instance));
            } else {
                self.active_pinned_conflict = None;
            }
        }
        // An edited preview is kept, and a closed or detached one is forgotten.
        self.preview_editors.retain(|preview| observed.iter().any(|tab| !tab.dirty
            && matches!(&tab.identity, WorkbenchTabIdentity::Editor { instance, .. } if instance == preview)));
        self.mixed_tabs
            .reconcile(self.workspace_generation, observed, preferred.clone());
        let live_tabs: Vec<_> = self
            .mixed_tabs
            .entries()
            .iter()
            .map(|tab| tab.identity.clone())
            .collect();
        self.mixed_panes.reconcile(&live_tabs);
        // A new tab opened through NativeEditor's own Ctrl+N/Save As is
        // initially unknown to WorkbenchPaneLayout. Reconcile appends new
        // identities to Primary by default; correct that projection to
        // whichever native view *actually owns* the editable buffer.
        for slot in [PaneSlot::Primary, PaneSlot::Secondary] {
            if let Some(owner) = self.editor_for_pane(slot) {
                for (instance, _) in owner.read(cx).tab_instances() {
                    let id = WorkbenchTabIdentity::Editor {
                        editor_epoch: self.editor_epoch,
                        instance,
                    };
                    if !self.mixed_panes.tabs_in(slot).contains(&id) {
                        self.mixed_panes.move_to(&id, slot);
                    }
                }
            }
        }
        // NativeEditor can open/activate a tab through its own shortcuts or
        // async Save As callbacks. Its currently selected owner must follow
        // the actual pane holding that identity, not remain in a stale pane.
        if let Some(identity) = preferred {
            self.mixed_panes.activate(&identity);
        }
        self.apply_restored_mixed_panes(cx);
        // Classic has one active content tab per pane. In unsplit mode the
        // mixed strip is authoritative even after session restoration, when
        // the legacy center_view flag can still point at an empty Terminal.
        if !self.mixed_panes.has_secondary() {
            if let Some(active) = self.mixed_tabs.active() {
                self.mixed_panes.activate(active);
            }
        }
        if !self
            .mixed_tab_context
            .as_ref()
            .is_some_and(|id| self.mixed_tabs.contains(id))
        {
            self.mixed_tab_context = None;
        }
    }

    /// Move a live EditorSession between two real NativeEditor view owners.
    /// Unlike a plain pane-layout move this transfers its *existing*
    /// document, drafts, undo history and identity without disk reload.
    fn transfer_editor_to_pane(
        &mut self,
        id: &WorkbenchTabIdentity,
        destination: PaneSlot,
        cx: &mut Context<Self>,
    ) -> bool {
        let WorkbenchTabIdentity::Editor {
            editor_epoch,
            instance,
        } = id
        else {
            return self.mixed_panes.move_to(id, destination);
        };
        if *editor_epoch != self.editor_epoch {
            return false;
        }
        let Some((source, source_editor)) = self.editor_for_instance(*instance, cx) else {
            return false;
        };
        if source == destination {
            return false;
        }
        self.editor_transfer_in_progress = true;
        let detached =
            source_editor.update(cx, |editor, cx| editor.take_tab_for_pane(*instance, cx));
        let Some(detached) = detached else {
            self.editor_transfer_in_progress = false;
            self.model.set_status(
                "Cannot move Editor tab while Chinese IME is composing; commit or cancel composition first",
            );
            cx.notify();
            return false;
        };
        let result = if let Some(target) = self.editor_for_pane(destination) {
            target.update(cx, |editor, cx| editor.install_tab_from_pane(detached, cx))
        } else {
            let mut tabs = EditorTabs::new(self.draft_store());
            match tabs.insert_from_pane(detached) {
                Ok(()) => {
                    match destination {
                        PaneSlot::Primary => self.install_editor(tabs, cx),
                        PaneSlot::Secondary => self.install_secondary_editor(tabs, cx),
                    }
                    Ok(())
                }
                Err(rejected) => Err(rejected),
            }
        };
        let success = match result {
            Ok(()) => {
                if source_editor.read(cx).tabs_empty() {
                    match source {
                        PaneSlot::Primary => self.editor = None,
                        PaneSlot::Secondary => self.secondary_editor = None,
                    }
                }
                self.mixed_panes.move_to(id, destination)
            }
            Err(rejected) => {
                // A capacity/duplicate failure is reversible because the
                // source stayed alive until the destination accepted its tab.
                let restored = source_editor
                    .update(cx, |editor, cx| editor.install_tab_from_pane(rejected, cx))
                    .is_ok();
                self.model.set_status(if restored {
                    "Editor pane move refused; original dirty buffer was kept"
                } else {
                    "Editor pane move failed; keep this workspace open for draft recovery"
                });
                false
            }
        };
        self.editor_transfer_in_progress = false;
        if success {
            self.sync_mixed_tabs(cx);
            self.save_mixed_pane_layout(cx);
        }
        cx.notify();
        success
    }

    fn unsplit_mixed_panes(&mut self, cx: &mut Context<Self>) {
        let secondary = self.mixed_panes.tabs_in(PaneSlot::Secondary).to_vec();
        for id in secondary {
            if matches!(id, WorkbenchTabIdentity::Editor { .. }) {
                if !self.transfer_editor_to_pane(&id, PaneSlot::Primary, cx) {
                    return;
                }
            }
        }
        self.mixed_panes.close_secondary();
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    fn mixed_tab_is_current(&self, id: &WorkbenchTabIdentity, cx: &App) -> bool {
        match id {
            WorkbenchTabIdentity::Host(target) => {
                !self.host_tab_is_detached(target)
                    && self.terminals.index_for_context(target).is_some()
            }
            WorkbenchTabIdentity::GitHistory => self.git_history_tab_open,
            WorkbenchTabIdentity::GitFileCompare(instance) => {
                self.git_compare_tabs.get(*instance).is_some()
            }
            WorkbenchTabIdentity::GitWorkingDiff(instance) => {
                self.working_diffs.get(*instance).is_some()
            }
            WorkbenchTabIdentity::GitBranchCompare(instance) => self
                .git_branch_range_tabs
                .iter()
                .any(|tab| tab.instance == *instance),
            WorkbenchTabIdentity::GitConflictCompare(instance) => {
                self.pinned_conflict_tabs.get(*instance).is_some()
            }
            WorkbenchTabIdentity::MarkdownPreview(instance) => {
                self.markdown_previews.get(*instance).is_some()
            }
            WorkbenchTabIdentity::WebPreview(id) => self.web_preview_record(id).is_some(),
            WorkbenchTabIdentity::Editor {
                editor_epoch,
                instance,
            } => {
                *editor_epoch == self.editor_epoch
                    && self.editor_for_instance(*instance, cx).is_some()
            }
        }
    }

    fn focus_mixed_tab(
        &mut self,
        id: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mixed_panes.active_in(self.mixed_panes.focused_pane()) != Some(id)
            && !self.allow_terminal_handoff(cx)
        {
            window.prevent_default();
            return;
        }
        if let WorkbenchTabIdentity::Host(target) = id {
            if self.host_tab_is_detached(target) {
                self.focus_detached_host_triple(
                    &target.handle,
                    target.workspace_id(),
                    target.tab_id(),
                    cx,
                );
                return;
            }
        }
        if !self.mixed_tab_is_current(id, cx) {
            self.mixed_tab_context = None;
            cx.notify();
            return;
        }
        // Validate native activation before changing the mixed-tab selection
        // or dismissing overlays. A blocked IME must keep the old owner active.
        if let WorkbenchTabIdentity::Editor { instance, .. } = id {
            let Some((_, owner)) = self.editor_for_instance(*instance, cx) else {
                return;
            };
            if !owner.update(cx, |editor, cx| editor.activate_tab_instance(*instance, cx)) {
                self.model
                    .set_status("Finish editor composition before switching tabs");
                cx.notify();
                return;
            }
        }
        // A real Editor/Terminal/Git tab leaves the center Dashboard without
        // touching the Agent Host session or unsaved editor contents.
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.uncover_workspace();
        self.global_agent_history_open = false;
        // Selecting or dragging an actual Tab is a newer user focus intent.
        // Never let an older Host recheck or deferred navigation steal it.
        self.agent_navigation.cancel();
        // The temporary read-only Diff only covers the primary viewport.
        // Selecting a primary Editor/Terminal tab restores it immediately,
        // while interactions with the secondary pane can continue alongside.
        if self.mixed_panes.tabs_in(PaneSlot::Primary).contains(id) {
            self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
            self.center_git_conflict = None;
        }
        self.mixed_tab_context = None;
        self.git_graph_center_open = false;
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.active_pinned_conflict = None;
        // A Secondary selection must not dismiss the read-only Primary preview.
        if self.mixed_panes.tabs_in(PaneSlot::Primary).contains(id) {
            self.explorer_preview_active = false;
        }
        self.git_original_active = false;
        self.mixed_tabs.select(id);
        self.mixed_panes.activate(id);
        match id {
            WorkbenchTabIdentity::Host(target) => {
                if let Some(index) = self.terminals.index_for_context(target) {
                    if self.terminals.active_tab != Some(index) {
                        self.terminal_key_queue.clear();
                        self.terminal_key_queue_target = None;
                        self.clear_terminal_text_inputs(cx);
                    }
                    self.terminals.activate(index);
                    self.center_view = CenterView::Terminal;
                    self.save_terminal_layout();
                    self.refresh_terminal_output(cx);
                    if self.mixed_panes.focused_pane() == PaneSlot::Secondary {
                        window.focus(&self.secondary_terminal_input.read(cx).focus_handle(cx), cx);
                    } else {
                        window.focus(&self.terminal_input.read(cx).focus_handle(cx), cx);
                    }
                }
            }
            WorkbenchTabIdentity::GitHistory => {
                self.git_graph_center_open = true;
                if !self.git_history_open {
                    self.git_history_open = true;
                    self.refresh_git_history(cx);
                }
            }
            WorkbenchTabIdentity::GitFileCompare(instance) => {
                self.active_git_compare_tab = Some(*instance);
                self.clear_terminal_text_inputs(cx);
            }
            WorkbenchTabIdentity::GitWorkingDiff(instance) => {
                self.active_working_diff = Some(*instance);
                self.clear_terminal_text_inputs(cx);
                self.refresh_working_diff(*instance, cx);
            }
            WorkbenchTabIdentity::GitBranchCompare(instance) => {
                self.active_branch_range_tab = Some(*instance);
                self.clear_terminal_text_inputs(cx);
            }
            WorkbenchTabIdentity::GitConflictCompare(instance) => {
                self.active_pinned_conflict = Some(*instance);
                self.clear_terminal_text_inputs(cx);
            }
            WorkbenchTabIdentity::MarkdownPreview(instance) => {
                self.markdown_previews.active = Some(*instance);
                self.clear_terminal_text_inputs(cx);
                if let Some(preview) = self.markdown_previews.get(*instance) {
                    window.focus(&preview.read(cx).focus_handle(cx), cx);
                }
            }
            WorkbenchTabIdentity::WebPreview(id) => {
                self.clear_terminal_text_inputs(cx);
                self.center_view = CenterView::Editor;
                let pane = self.mixed_panes.focused_pane();
                self.sync_web_preview_address(pane, id, cx);
                self.native_web_preview.borrow_mut().request_focus(pane, id);
            }
            WorkbenchTabIdentity::Editor { instance, .. } => {
                // A focused Editor has a different native text input owner;
                // cancel any leftover Terminal phonetic composition first.
                self.clear_terminal_text_inputs(cx);
                if let Some((_, editor)) = self.editor_for_instance(*instance, cx) {
                    self.center_view = CenterView::Editor;
                    window.focus(&editor.read(cx).focus_handle(cx), cx);
                }
            }
        }
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    /// Pointer focus on the primary terminal must select that pane's
    /// authenticated Host target before raw keys enter TerminalDock.
    fn focus_mixed_terminal_pane(&mut self, pane: PaneSlot, cx: &mut Context<Self>) -> bool {
        if !self.mixed_panes.has_secondary() {
            return pane == PaneSlot::Primary;
        }
        let Some(WorkbenchTabIdentity::Host(target)) = self.mixed_panes.active_in(pane).cloned()
        else {
            return false;
        };
        let Some(index) = self.terminals.index_for_context(&target) else {
            return false;
        };
        let is_live = self.terminals.context_target_is_live(&target);
        let changed =
            self.terminals.active_tab != Some(index) || self.mixed_panes.focused_pane() != pane;
        if changed && is_live && !self.allow_terminal_handoff(cx) {
            return false;
        }
        self.mixed_panes.focus_pane(pane);
        if changed {
            self.terminal_key_release_gate.clear();
            self.terminal_focus_lease = None;
            self.terminal_key_queue_target = None;
            self.clear_terminal_text_inputs(cx);
        }
        self.terminals.activate(index);
        self.explorer_preview_active = false;
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.markdown_previews.active = None;
        self.center_view = CenterView::Terminal;
        if is_live {
            self.refresh_terminal_output(cx);
        }
        self.save_mixed_pane_layout(cx);
        cx.notify();
        true
    }

    /// One review covers the exact requested tabs, including Close Others
    /// and Close to Right. All process inspection is off the UI thread.
    fn review_and_close_tabs(
        &mut self,
        ids: Vec<WorkbenchTabIdentity>,
        confirmed: Vec<WorkbenchTabIdentity>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use alera_gpui_desktop::terminal::TerminalCloseInspection;
        if ids.is_empty() || self.host_tab_close_review_pending {
            return;
        }
        let targets = ids
            .iter()
            .filter_map(|id| {
                if let WorkbenchTabIdentity::Host(target) = id {
                    Some(target.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        if targets.is_empty()
            || !self
                .native_settings
                .terminal_confirm_close_running_processes
        {
            for id in &ids {
                self.close_mixed_tab_with_discard(id, confirmed.contains(id), cx);
            }
            return;
        }
        if self.terminals.session_list_is_stale()
            || !ids.iter().all(|id| self.mixed_tab_is_current(id, cx))
        {
            self.terminals.status = "Refresh Host sessions before closing tabs".into();
            self.refresh_terminals(cx);
            cx.notify();
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.terminals.status = "Host CLI unavailable; tabs were not closed".into();
            cx.notify();
            return;
        };
        let window_handle = window.window_handle();
        self.host_tab_close_review_pending = true;
        self.terminals.status = "Checking running terminal processes...".into();
        cx.spawn(async move |owner, cx| {
            let reports = cx
                .background_spawn(async move {
                    targets
                        .into_iter()
                        .map(|target| {
                            let report = bridge
                                .inspect_verified_terminal_close(&target)
                                .unwrap_or(TerminalCloseInspection::Unknown);
                            (target, report)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                // Release the Workbench entity borrow before opening a
                // dialog on its original window.
                view.host_tab_close_review_pending = false;
                cx.notify();
                let owner = cx.entity().downgrade();
                cx.defer(move |cx| {
                    let _ = window_handle.update(cx, |_, window, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            view.finish_terminal_close_review(ids, confirmed, reports, window, cx);
                        });
                    });
                });
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_terminal_close_review(
        &mut self,
        ids: Vec<WorkbenchTabIdentity>,
        confirmed: Vec<WorkbenchTabIdentity>,
        reports: Vec<(
            TerminalTabContextTarget,
            alera_gpui_desktop::terminal::TerminalCloseInspection,
        )>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use alera_gpui_desktop::terminal::TerminalCloseInspection;
        if !self.shortcut_ready_beside_bots(window, cx)
            || self.terminals.session_list_is_stale()
            || !ids.iter().all(|id| self.mixed_tab_is_current(id, cx))
        {
            self.terminals.status = "Close review expired; retry from the current tabs".into();
            cx.notify();
            return;
        }
        let locale = self.settings_menu_locale;
        let mut warnings = Vec::new();
        for (target, report) in reports {
            let active = self.terminals.sessions.iter().any(|session| {
                session.running
                    && session.handle == target.handle
                    && session.workspace_id == target.workspace_id()
                    && session.tab_id == target.tab_id()
                    && session.agent_state
                        == Some(alera_gpui_desktop::terminal::AgentActivityState::Working)
            });
            let description = if active {
                Some("Agent is actively working".to_owned())
            } else {
                match report {
                    TerminalCloseInspection::Idle => None,
                    TerminalCloseInspection::BusyAgent => Some("Agent is actively working".into()),
                    TerminalCloseInspection::BusyProcesses(names) => Some(if names.is_empty() {
                        "A command is still running".into()
                    } else {
                        format!("Running processes: {}", names.join(", "))
                    }),
                    TerminalCloseInspection::Unknown => {
                        Some("Running processes could not be verified".into())
                    }
                }
            };
            if let Some(description) = description {
                let title = self
                    .terminals
                    .index_for_context(&target)
                    .and_then(|index| self.terminals.tabs.get(index))
                    .map(|tab| tab.title.clone())
                    .unwrap_or_else(|| tr(locale, "Terminal"));
                warnings.push(format!(
                    "{}: {}",
                    title,
                    tr_message(locale, &description)
                ));
            }
        }
        if warnings.is_empty() {
            self.close_reviewed_tabs(&ids, &confirmed, cx);
            return;
        }
        let owner = cx.entity().downgrade();
        self.terminals.status = "Waiting for busy terminal close confirmation".into();
        window.open_alert_dialog(cx,move|dialog,_,_|{
            let owner=owner.clone();
            let ids=ids.clone();
            let confirmed=confirmed.clone();
            dialog.title(tr(locale,"Close Busy Terminals?")).width(px(480.)).confirm()
                .ok_text(tr(locale,"Stop And Close"))
                .cancel_text(tr(locale, "Cancel"))
                .description(div().flex().flex_col().gap_2()
                    .child(tr_message(locale, &format!("Closing {} selected tab(s) will terminate their terminal sessions. Stop and close?",ids.len())))
                    .children(warnings.iter().take(12).cloned().map(|warning|div().text_sm().child(warning)))
                    .children((warnings.len()>12).then(||div().text_sm().child(tr_message(locale, &format!("{} more busy or unverified terminal(s)",warnings.len()-12))))))
                .on_ok(move|_,_,cx|{
                    let _=owner.update(cx,|view,cx|view.close_reviewed_tabs(&ids,&confirmed,cx));
                    true
                })
        });
        cx.notify();
    }

    fn close_reviewed_tabs(
        &mut self,
        ids: &[WorkbenchTabIdentity],
        confirmed: &[WorkbenchTabIdentity],
        cx: &mut Context<Self>,
    ) {
        if self.terminals.session_list_is_stale()
            || !ids.iter().all(|id| self.mixed_tab_is_current(id, cx))
        {
            self.terminals.status = "Close review no longer matches the current tabs".into();
            cx.notify();
            return;
        }
        for id in ids {
            if let WorkbenchTabIdentity::Host(target) = id {
                self.close_verified_host_tab(target.clone(), true, cx);
            } else {
                // An editor edited after the confirmation still refuses to close.
                self.close_mixed_tab_with_discard(id, confirmed.contains(id), cx);
            }
        }
    }

    fn request_close_mixed_tab(
        &mut self,
        id: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mixed_tab_is_current(id, cx) {
            self.request_close_tabs(vec![id.clone()], window, cx);
        }
    }

    fn close_mixed_tab(&mut self, id: &WorkbenchTabIdentity, cx: &mut Context<Self>) {
        self.close_mixed_tab_with_discard(id, false, cx);
    }

    fn close_mixed_tab_with_discard(
        &mut self,
        id: &WorkbenchTabIdentity,
        confirmed_discard: bool,
        cx: &mut Context<Self>,
    ) {
        if let WorkbenchTabIdentity::Host(target) = id {
            if self.host_tab_is_detached(target) {
                self.focus_detached_host_triple(
                    &target.handle,
                    target.workspace_id(),
                    target.tab_id(),
                    cx,
                );
                return;
            }
        }
        if !self.mixed_tab_is_current(id, cx) {
            self.mixed_tab_context = None;
            cx.notify();
            return;
        }
        self.mixed_tab_context = None;
        self.shown_places.wish_close(id);
        match id {
            WorkbenchTabIdentity::Host(target) => {
                self.close_verified_host_tab(target.clone(), false, cx);
                return;
            }
            WorkbenchTabIdentity::GitHistory => {
                self.git_graph_range_anchor = None;
                if self.git_graph_compare_center {
                    self.close_center_branch_compare(cx);
                } else {
                    self.git_graph_preview_queue.cancel();
                    self.git_graph_preview_cache.clear();
                }
                self.set_mcp_git_history_tab_open(false);
                self.git_graph_center_open = false;
                self.git_history_open = false;
                self.git_history_cancel.store(true, Ordering::Release);
                self.git_history_request = self.git_history_request.wrapping_add(1);
                self.git_history_loading = false;
                self.git_history_watch_pending = false;
            }
            WorkbenchTabIdentity::GitFileCompare(instance) => {
                self.git_compare_tabs.close(*instance);
                self.git_compare_find.remove(
                    &native_git_compare_viewport::CompareViewportOwner::Pinned(*instance),
                );
                self.git_compare_viewports.retain(|key, _| {
                    key.owner
                        != native_git_compare_viewport::CompareViewportOwner::Pinned(*instance)
                });
                if self.active_git_compare_tab == Some(*instance) {
                    self.active_git_compare_tab = None;
                    self.active_branch_range_tab = None;
                    self.active_working_diff = None;
                    self.markdown_previews.active = None;
                }
            }
            WorkbenchTabIdentity::GitWorkingDiff(instance) => self.close_working_diff(*instance),
            WorkbenchTabIdentity::GitBranchCompare(instance) => {
                self.retire_branch_range_viewports(*instance);
                self.git_branch_range_tabs
                    .retain(|tab| tab.instance != *instance);
                if self.active_branch_range_tab == Some(*instance) {
                    self.active_branch_range_tab = None;
                }
            }
            WorkbenchTabIdentity::MarkdownPreview(instance) => {
                self.markdown_previews.close(*instance)
            }
            WorkbenchTabIdentity::WebPreview(id) => {
                self.remove_web_preview_tab(id, cx);
                return;
            }
            WorkbenchTabIdentity::GitConflictCompare(instance) => {
                self.pinned_conflict_tabs.close(*instance);
                if self.active_pinned_conflict == Some(*instance) {
                    self.active_pinned_conflict = None;
                }
            }
            WorkbenchTabIdentity::Editor { instance, .. } => {
                if let Some((slot, editor)) = self.editor_for_instance(*instance, cx) {
                    let closed = editor.update(cx, |editor, cx| {
                        if confirmed_discard {
                            editor.close_tab_instance_confirmed_discard(*instance, cx)
                        } else {
                            editor.close_tab_instance(*instance, cx)
                        }
                    });
                    self.model
                        .set_status(editor.read(cx).status_text().to_owned());
                    if closed && editor.read(cx).tabs_empty() {
                        match slot {
                            PaneSlot::Primary => self.editor = None,
                            PaneSlot::Secondary => self.secondary_editor = None,
                        }
                        if self.editor.is_none() && self.secondary_editor.is_none() {
                            self.center_view = CenterView::Terminal;
                        }
                    }
                }
            }
        }
        self.sync_mixed_tabs(cx);
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    /// Match Classic's trailing Tab-strip drop target. A same-pane drop
    /// appends the existing identity; a cross-pane drop transfers the real
    /// Editor owner (or moves the read-only Graph/Host tab identity) first.
    /// Never duplicate PTYs, discard drafts, or apply stale-workspace drags.
    fn drop_mixed_tab_on_strip_tail(
        &mut self,
        drag: &MixedTabDrag,
        destination: PaneSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.workspace_generation != self.workspace_generation
            || !self.mixed_tab_is_current(&drag.identity, cx)
            || !self.mixed_tabs.contains(&drag.identity)
        {
            return;
        }
        let already_here = self
            .mixed_panes
            .tabs_in(destination)
            .contains(&drag.identity);
        if !already_here && !self.transfer_editor_to_pane(&drag.identity, destination, cx) {
            return;
        }
        let pane_reordered = self.mixed_panes.move_to_end(&drag.identity, destination);
        let global_reordered = self.mixed_tabs.move_to_end(&drag.identity);
        self.focus_mixed_tab(&drag.identity, window, cx);
        if !already_here {
            self.refresh_terminal_split_output(cx);
        }
        if pane_reordered || global_reordered || !already_here {
            self.save_mixed_pane_layout(cx);
            cx.notify();
        }
    }

    fn reorder_mixed_tab(
        &mut self,
        drag: &MixedTabDrag,
        target: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if drag.workspace_generation != self.workspace_generation
            || !self.mixed_tab_is_current(&drag.identity, cx)
            || !self.mixed_tab_is_current(target, cx)
        {
            return;
        }
        let destination = if self
            .mixed_panes
            .tabs_in(PaneSlot::Secondary)
            .contains(target)
        {
            PaneSlot::Secondary
        } else if self.mixed_panes.tabs_in(PaneSlot::Primary).contains(target) {
            PaneSlot::Primary
        } else {
            return;
        };
        let source_in_destination = self
            .mixed_panes
            .tabs_in(destination)
            .contains(&drag.identity);
        if !source_in_destination {
            let moved = if matches!(
                drag.identity,
                WorkbenchTabIdentity::GitHistory
                    | WorkbenchTabIdentity::GitFileCompare(_)
                    | WorkbenchTabIdentity::GitWorkingDiff(_)
                    | WorkbenchTabIdentity::GitBranchCompare(_)
                    | WorkbenchTabIdentity::GitConflictCompare(_)
                    | WorkbenchTabIdentity::MarkdownPreview(_)
                    | WorkbenchTabIdentity::WebPreview(_)
            ) {
                self.mixed_panes.move_to(&drag.identity, destination)
            } else {
                self.transfer_editor_to_pane(&drag.identity, destination, cx)
            };
            if !moved {
                return;
            }
        }
        let pane_reordered = self.mixed_panes.reorder_within(&drag.identity, target);
        let global_reordered = self.mixed_tabs.move_to(&drag.identity, target);
        if pane_reordered || global_reordered || !source_in_destination {
            // Pane membership alone does not change TerminalDock.active_tab.
            // If a Host Agent is dragged across panes, synchronize the real
            // TUI output/input owner immediately, just like clicking its tab.
            // Otherwise the old Terminal can remain on screen under the
            // moved Agent chip until the next manual focus change.
            let dropped_focus = self
                .mixed_panes
                .post_cross_pane_drop_focus(&drag.identity, !source_in_destination);
            if let Some(identity) = dropped_focus {
                self.focus_mixed_tab(&identity, window, cx);
            } else {
                self.save_mixed_pane_layout(cx);
            }
            if !source_in_destination {
                self.refresh_terminal_split_output(cx);
            }
            cx.notify();
        }
    }

    fn apply_mixed_tab_context(
        &mut self,
        action: MixedContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.mixed_tab_context.take() else {
            return;
        };
        if !self.mixed_tab_is_current(&id, cx) || !self.mixed_tabs.contains(&id) {
            cx.notify();
            return;
        }
        match action {
            MixedContextAction::DetachWindow => {
                if matches!(&id, WorkbenchTabIdentity::Editor { .. }) {
                    self.request_detach_editor_tab(&id, window, cx);
                } else if matches!(&id, WorkbenchTabIdentity::WebPreview(_)) {
                    self.request_detach_web_preview_tab(&id, window, cx);
                } else {
                    self.request_detach_host_tab(&id, window, cx);
                }
                return;
            }
            MixedContextAction::OpenExternalTerminal => {
                self.request_open_external_terminal(&id, cx);
                return;
            }
            MixedContextAction::GenerateTitle => {
                if let Some(observed) = self.agent_title_for_tab(&id).cloned() {
                    self.request_agent_title_generation(observed, cx);
                }
                return;
            }
            MixedContextAction::UseAutomaticTitle => {
                if let Some(observed) = self.agent_title_for_tab(&id).cloned() {
                    self.use_automatic_title(observed, cx);
                }
                return;
            }
            MixedContextAction::ChangeTitle => {
                self.request_host_title_change(&id, window, cx);
                return;
            }
            MixedContextAction::ReloadDocument
            | MixedContextAction::OpenDefaultApplication
            | MixedContextAction::RevealFile
            | MixedContextAction::ViewFileHistory
            | MixedContextAction::CompareLatestRevision
            | MixedContextAction::CompareWithBranch => {
                self.run_mixed_tab_file_action(&id, action, window, cx);
                return;
            }
            MixedContextAction::SplitRight
            | MixedContextAction::SplitDown
            | MixedContextAction::SplitLeft
            | MixedContextAction::SplitUp => {
                let direction = match action {
                    MixedContextAction::SplitRight => PaneDirection::Right,
                    MixedContextAction::SplitDown => PaneDirection::Down,
                    MixedContextAction::SplitLeft => PaneDirection::Left,
                    MixedContextAction::SplitUp => PaneDirection::Up,
                    _ => unreachable!(),
                };
                self.request_directional_split(&id, direction, window, cx);
            }
            MixedContextAction::Focus => self.focus_mixed_tab(&id, window, cx),
            MixedContextAction::KeepOpen => self.keep_preview_tab(&id, cx),
            MixedContextAction::TogglePin => match &id {
                WorkbenchTabIdentity::Host(target) => {
                    self.toggle_host_tab_pinned(target.clone(), cx);
                }
                WorkbenchTabIdentity::Editor { .. }
                | WorkbenchTabIdentity::GitHistory
                | WorkbenchTabIdentity::GitFileCompare(_)
                | WorkbenchTabIdentity::GitWorkingDiff(_)
                | WorkbenchTabIdentity::GitBranchCompare(_)
                | WorkbenchTabIdentity::GitConflictCompare(_)
                | WorkbenchTabIdentity::MarkdownPreview(_)
                | WorkbenchTabIdentity::WebPreview(_) => {
                    let next = !self.mixed_tabs.is_pinned(&id);
                    if next {
                        self.keep_preview_tab(&id, cx);
                    }
                    if self.mixed_tabs.set_pinned(&id, next) {
                        self.save_mixed_pane_layout(cx);
                    }
                }
            },
            MixedContextAction::Close => self.request_close_mixed_tab(&id, window, cx),
            MixedContextAction::CloseOthers | MixedContextAction::CloseToRight => {
                let targets = self.mixed_panes.close_unpinned_candidates(
                    &id,
                    matches!(action, MixedContextAction::CloseToRight),
                    self.mixed_tabs.pinned(),
                );
                self.request_close_tabs(targets, window, cx);
            }
            MixedContextAction::MoveLeft | MixedContextAction::MoveRight => {
                if let Some(other) = self
                    .mixed_panes
                    .adjacent_tab(&id, matches!(action, MixedContextAction::MoveRight))
                {
                    self.mixed_panes.reorder_within(&id, &other);
                    self.mixed_tabs.move_to(&id, &other);
                }
            }
            MixedContextAction::SecondPane => {
                // Host stays in its Host-owned runtime; Editor transfers its
                // existing EditorSession into an independent native viewport.
                let moved = if matches!(
                    id,
                    WorkbenchTabIdentity::GitHistory
                        | WorkbenchTabIdentity::GitFileCompare(_)
                        | WorkbenchTabIdentity::GitWorkingDiff(_)
                        | WorkbenchTabIdentity::GitBranchCompare(_)
                        | WorkbenchTabIdentity::GitConflictCompare(_)
                        | WorkbenchTabIdentity::MarkdownPreview(_)
                        | WorkbenchTabIdentity::WebPreview(_)
                ) {
                    self.mixed_panes.move_to(&id, PaneSlot::Secondary)
                } else {
                    self.transfer_editor_to_pane(&id, PaneSlot::Secondary, cx)
                };
                if moved {
                    self.focus_mixed_tab(&id, window, cx);
                    self.refresh_terminal_split_output(cx);
                }
            }
            MixedContextAction::FirstPane => {
                let moved = if matches!(
                    id,
                    WorkbenchTabIdentity::GitHistory
                        | WorkbenchTabIdentity::GitFileCompare(_)
                        | WorkbenchTabIdentity::GitWorkingDiff(_)
                        | WorkbenchTabIdentity::GitBranchCompare(_)
                        | WorkbenchTabIdentity::GitConflictCompare(_)
                        | WorkbenchTabIdentity::MarkdownPreview(_)
                        | WorkbenchTabIdentity::WebPreview(_)
                ) {
                    self.mixed_panes.move_to(&id, PaneSlot::Primary)
                } else {
                    self.transfer_editor_to_pane(&id, PaneSlot::Primary, cx)
                };
                if moved {
                    self.focus_mixed_tab(&id, window, cx);
                    self.refresh_terminal_split_output(cx);
                }
            }
        }
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    fn toggle_terminal_split(&mut self, cx: &mut Context<Self>) {
        if self.mixed_panes.has_secondary() {
            self.terminals.status =
                "Close the Workbench split before opening a legacy Terminal preview".into();
            cx.notify();
            return;
        }
        if self.detached_host_window.is_some() {
            // The legacy Terminal-only split chooses arbitrary Dock entries.
            // Mixed Workbench splits already exclude detached identities.
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Return the detached terminal before using the legacy Terminal split",
            ));
            cx.notify();
            return;
        }
        if self.terminal_panes.secondary.is_some() {
            if let Some(target) = self
                .terminal_panes
                .secondary_index(&self.terminals)
                .and_then(|i| self.terminals.context_target_at(i))
            {
                if self
                    .terminal_line_selection
                    .as_ref()
                    .is_some_and(|s| s.belongs_to_target(&target))
                {
                    self.terminal_line_selection = None;
                }
            }
            if self.terminal_drag_edge_pane == Some(PaneSlot::Secondary) {
                self.terminal_drag_edge_pane = None;
            }
            self.terminal_panes.close_secondary();
            self.terminals.status =
                "Second terminal preview pane closed; Host sessions remain alive".into();
        } else if self.terminal_panes.split(&self.terminals) {
            self.terminals.status =
                "Split Terminal opened with an existing attached session".into();
            self.refresh_terminal_split_output(cx);
        } else {
            self.terminals.status =
                "Attach a second running Host session before splitting Terminal".into();
        }
        cx.notify();
    }

    fn switch_terminal_split_focus(&mut self, cx: &mut Context<Self>) -> bool {
        if self.detached_host_window.is_some() || self.mixed_panes.has_secondary() {
            return false;
        }
        // Preserve the existing focus-swap semantics. Never move a queued
        // key, an IME composition or an unreleased TUI button to another PTY.
        if !self.allow_terminal_handoff(cx) {
            return false;
        }
        let switched = self.terminal_panes.switch_focus(&mut self.terminals);
        if switched {
            self.terminal_drag_edge_pane = None;
            if let Some(selection) = self.terminal_line_selection.as_mut() {
                selection.finish();
            }
            self.terminal_key_release_gate.clear();
            self.terminal_focus_lease = None;
            self.clear_terminal_text_inputs(cx);
            self.terminal_key_queue_target = None;
            self.save_terminal_layout();
            self.refresh_terminal_output(cx);
            self.refresh_terminal_split_output(cx);
        }
        cx.notify();
        switched
    }

    fn refresh_terminal_split_output(&mut self, cx: &mut Context<Self>) {
        if self.terminal_split_read_loading {
            return;
        }
        // The legacy Host-only split and the mixed Workbench split share the
        // same guarded read path. In a mixed split, poll whichever Host pane
        // is *not* focused; don't allow the global TerminalDock active tab to
        // cause one Host to be polled twice while the other stays frozen.
        let index = if self.mixed_panes.has_secondary() {
            self.mixed_panes
                .background_host_target()
                .and_then(|target| self.terminals.index_for_context(target))
        } else {
            self.terminal_panes.secondary_index(&self.terminals)
        };
        let Some(index) = index else {
            return;
        };
        let Some(ticket) = self.terminals.ticket_at(index) else {
            return;
        };
        if let Some(tab) = self.terminals.tabs.get(index) {
            if tab.defer_stream_fallback()
                || self.terminal_stream.as_ref().is_some_and(|bridge| {
                    bridge.is_observing(&tab.handle, &tab.workspace_id, &tab.tab_id)
                })
            {
                return;
            }
        }
        if self.terminals.active_ticket().as_ref() == Some(&ticket) {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            return;
        };
        let generation = self.workspace_generation;
        self.terminal_split_read_loading = true;
        cx.spawn(async move |view, cx| {
            let handle = ticket.handle.clone();
            let cursor = ticket.cursor;
            let max_bytes = ticket.max_bytes;
            let result = cx
                .background_spawn(async move {
                    bridge.read_terminal_bounded(&handle, cursor, max_bytes)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation {
                    return;
                }
                view.terminal_split_read_loading = false;
                let still_visible = if view.mixed_panes.has_secondary() {
                    view.mixed_panes
                        .background_host_target()
                        .and_then(|target| view.terminals.index_for_context(target))
                        .and_then(|index| view.terminals.ticket_at(index))
                        .as_ref()
                        == Some(&ticket)
                } else {
                    view.terminal_panes
                        .secondary_index(&view.terminals)
                        .and_then(|index| view.terminals.ticket_at(index))
                        .as_ref()
                        == Some(&ticket)
                };
                if !still_visible {
                    return;
                }
                if let Ok(chunk) = result {
                    let had_output = !chunk.text.is_empty();
                    if view
                        .terminals
                        .apply_workspace_read(generation, &ticket, chunk)
                    {
                        if had_output {
                            view.terminal_poll_cadence.record_activity(Instant::now());
                        }
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn refresh_agent_hook_switches(&mut self, cx: &mut Context<Self>) {
        if self.agent_hook_switches_loading || self.agent_hook_write_loading {
            return;
        }
        self.agent_hook_switches_last_refresh = Instant::now();
        if self.runtime_bridge.is_none() {
            self.runtime_bridge = RuntimeCliBridge::discover().ok();
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_hook_switches = None;
            self.agent_notification_delivery.on_host_reconnected();
            return;
        };
        self.agent_hook_switches_loading = true;
        self.agent_hook_switches_request = self.agent_hook_switches_request.wrapping_add(1);
        let request = self.agent_hook_switches_request;
        cx.spawn(async move |view, cx| {
            let (result, elapsed_ms) = cx
                .background_spawn(async move {
                    let started = Instant::now();
                    let result = bridge.agent_hook_settings_versioned_snapshot();
                    (result, started.elapsed().as_millis() as u64)
                })
                .await;
            view.update(cx, |view, cx| {
                if view.agent_hook_switches_request != request {
                    return;
                }
                view.agent_hook_switches_loading = false;
                match result {
                    Ok(switches) => {
                        if view
                            .agent_hook_switches
                            .as_ref()
                            .map(|state| &state.switches)
                            != Some(&switches.switches)
                        {
                            view.agent_notification_delivery.on_host_reconnected();
                        }
                        view.agent_hook_switches = Some(switches);
                    }
                    Err(error) => {
                        let error_kind =
                            alera_gpui_desktop::native_rpc_client::classify_io_error_kind(&error);
                        native_diagnostics::record_error(
                            native_diagnostics::Level::Warning,
                            "runtime.agent_hooks_refresh_failed",
                            error_kind,
                            elapsed_ms,
                        );
                        if error.kind() == std::io::ErrorKind::TimedOut
                            && view.agent_hook_switches.is_some()
                        {
                            // Preserve already-confirmed hook switches across a
                            // transient timeout; never infer unconfirmed hooks.
                        } else {
                            // Older Host/CLI, malformed readback or disconnected:
                            // never infer which hooks were enabled.
                            view.agent_hook_switches = None;
                            view.agent_notification_delivery.on_host_reconnected();
                        }
                    }
                }
                view.observe_agent_notification_status();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A Provider toggle is never optimistic. Require a Host-authenticated
    /// versioned snapshot and exactly one in-flight CAS; any conflict or CLI
    /// incompatibility invalidates Native's local permission cache.
    fn change_agent_hook_setting(
        &mut self,
        agent: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if !alera_gpui_desktop::settings_menu_catalog::agent_hook_setting_id_supported(agent)
            || self.agent_hook_write_loading
        {
            return;
        }
        let Some(observed) = self.agent_hook_switches.clone() else {
            self.agent_hook_ui_status = "Host Hook settings unavailable; refresh required".into();
            cx.notify();
            return;
        };
        if observed.switches.get(agent).copied().unwrap_or(false) == enabled {
            return;
        }
        let Some(bridge) = self.runtime_bridge.clone() else {
            self.agent_hook_ui_status = "Existing Runtime Host unavailable".into();
            cx.notify();
            return;
        };
        self.agent_hook_write_loading = true;
        self.agent_hook_ui_status = format!("Saving {agent} Hook through Runtime Host…");
        // Discard any earlier in-flight read from before this CAS.
        self.agent_hook_switches_request = self.agent_hook_switches_request.wrapping_add(1);
        self.agent_hook_switches_loading = false;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge.agent_hook_settings_compare_and_set(&observed, agent, enabled)
                })
                .await;
            view.update(cx, |view, cx| {
                view.agent_hook_write_loading = false;
                match result {
                    Ok(snapshot) => {
                        view.agent_hook_switches = Some(snapshot);
                        view.agent_hook_ui_status =
                            format!("Runtime Host confirmed {agent} Hook setting");
                    }
                    Err(_) => {
                        view.agent_hook_switches = None;
                        view.agent_hook_ui_status =
                            "Host Hook CAS rejected or unavailable; refresh and retry".into();
                    }
                }
                // No stale Waiting/Blocked notice may survive an operational
                // Hook toggle, even when the Host changes the provider set.
                view.agent_notification_delivery.on_host_reconnected();
                view.observe_agent_notification_status();
                view.agent_hook_switches_last_refresh = Instant::now()
                    .checked_sub(Duration::from_secs(30))
                    .unwrap_or_else(Instant::now);
                view.refresh_agent_hook_switches(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn native_agent_notification_policy(&self) -> AgentNotificationPolicy {
        // The runtime Host is the only settings owner. Missing, stale or
        // incompatible settings fail closed, never invent an opt-in.
        let enabled = self.settings_shared_error.is_none()
            && self
                .settings_extra_values
                .get("agents.agentStatusNotificationsEnabled")
                .and_then(serde_json::Value::as_bool)
                == Some(true);
        let include_finished = self
            .settings_extra_values
            .get("agents.agentStatusFinishedNotificationsEnabled")
            .and_then(serde_json::Value::as_bool)
            == Some(true);
        let enabled_sessions = enabled_notice_sessions(
            &self.terminals.sessions,
            self.agent_hook_switches
                .as_ref()
                .map(|state| &state.switches),
        );
        let has_hook = !self.terminals.session_list_is_stale()
            && enabled_sessions
                .iter()
                .any(|s| s.running && s.agent_type.is_some() && s.agent_state.is_some());
        // Classic currently owns production Toast delivery. Only an
        // explicitly isolated *debug* process may exercise the Windows
        // presenter; release builds can never silently duplicate Classic.
        let manual_test_owner = cfg!(all(windows, debug_assertions))
            && std::env::var_os("ALERA_GPUI_AGENT_TOAST_EXCLUSIVE_TEST")
                == Some(std::ffi::OsString::from("1"));
        AgentNotificationPolicy {
            hooks_enabled: has_hook,
            notifications_enabled: enabled,
            include_finished,
            native_owns_delivery: manual_test_owner,
        }
    }

    fn observe_agent_notification_status(&mut self) {
        #[cfg(windows)]
        {
            let count = alera_gpui_desktop::agent_status_visual::desktop_attention_count(
                &self.terminals.sessions,
                !self.terminals.session_list_is_stale(),
            );
            let show_badge = self.settings_shared_error.is_none()
                && self
                    .settings_extra_values
                    .get("general.showDockBadge")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true);
            crate::native_tray::set_presence(count, show_badge);
        }
        let policy = self.native_agent_notification_policy();
        let now_ms = self.agent_notification_clock.elapsed().as_millis() as u64;
        let enabled_sessions = enabled_notice_sessions(
            &self.terminals.sessions,
            self.agent_hook_switches
                .as_ref()
                .map(|state| &state.switches),
        );
        self.agent_notification_delivery
            .observe(&enabled_sessions, now_ms, policy);
    }

    fn flush_agent_notification_delivery(&mut self, cx: &mut Context<Self>) {
        self.sync_agent_awake(cx);
        self.observe_agent_notification_status();
        let policy = self.native_agent_notification_policy();
        let now_ms = self.agent_notification_clock.elapsed().as_millis() as u64;
        let enabled_sessions = enabled_notice_sessions(
            &self.terminals.sessions,
            self.agent_hook_switches
                .as_ref()
                .map(|state| &state.switches),
        );
        let notices = self
            .agent_notification_delivery
            .drain(&enabled_sessions, now_ms, policy);
        if !notices.is_empty() {
            #[cfg(windows)]
            if let Err(error) = self
                .agent_windows_toast
                .show(self.settings_menu_locale, &notices)
            {
                // Do not report a toast as delivered when Windows rejects
                // Native AUMID registration/notification permission.
                self.agent_status = format!("Windows Agent notice unavailable: {error}");
                cx.notify();
            }
        }
        // Toast.Show() can succeed before Windows reports an asynchronous
        // delivery error. Never silently present that as a delivered notice.
        #[cfg(windows)]
        if let Some(error) = self.agent_windows_toast.take_failure() {
            self.agent_status = format!("Windows Agent notice failed: {error}");
            cx.notify();
        }
        #[cfg(windows)]
        if let Some(clicked) = self.agent_windows_toast.take_activation() {
            self.agent_navigation
                .begin(clicked.into(), AgentNavigationSource::Toast);
            cx.notify();
        }
    }

    fn activate_agent_target(
        &mut self,
        notice: AgentNavigationTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // This identity has already been checked against the live Host.
        // Focus is allowed only while the original user-navigation intent
        // remains current; the deferred caller verifies the queue epoch.
        let source = self
            .agent_navigation
            .source()
            .unwrap_or(AgentNavigationSource::Dashboard);

        if self.terminal_list_loading {
            self.agent_navigation.hold(notice);
            return;
        }
        if self.terminals.session_list_is_stale() || self.terminals.sessions.is_empty() {
            if self.agent_navigation.retry(notice) {
                self.refresh_terminals(cx);
            } else {
                self.agent_navigation.cancel();
                self.terminals.status =
                    "Cannot verify Agent navigation: Host session list is unavailable".into();
                cx.notify();
            }
            return;
        }
        let verified = if source == AgentNavigationSource::Sidebar {
            alera_gpui_desktop::agent_status_notifications::validated_sidebar_navigation_target(
                &notice,
                &self.terminals.sessions,
            )
        } else {
            validated_agent_navigation_target(&notice, &self.terminals.sessions)
        };
        if verified.is_none() {
            self.agent_navigation.cancel();
            self.terminals.status =
                "Agent navigation target is stale; Host session no longer exists".into();
            cx.notify();
            return;
        }

        if self.focus_detached_host_triple(
            &notice.session_id,
            &notice.workspace_id,
            &notice.tab_id,
            cx,
        ) {
            self.agent_navigation.cancel();
            self.clear_dashboard_popup_state();
            self.global_agent_maximized = false;
            self.global_agent_history_open = false;
            cx.notify();
            return;
        }
        let current_workspace =
            select_registered_host_workspace(self.model.root(), &self.mcp_host_workspaces).ok();
        if current_workspace.as_deref() != Some(notice.workspace_id.as_str()) {
            // Never infer a Host workspace from a repo label. A successful
            // cross-workspace switch invalidates the old deferred epoch, and
            // the exact Host identity is explicitly requeued for fresh checks.
            if self.mcp_host_workspaces_loading {
                self.agent_navigation.hold(notice);
                return;
            }
            match resolve_registered_host_workspace_path(
                &notice.workspace_id,
                &self.mcp_host_workspaces,
            ) {
                Ok(target_root) => {
                    if self.model.root() == target_root.as_path() {
                        self.agent_navigation.cancel();
                        self.terminals.status =
                            "Host registered multiple Workspace IDs at one path; cannot select exact owner"
                                .into();
                        cx.notify();
                        return;
                    }
                    self.switch_workspace(target_root.clone(), cx);
                    if self.model.root() != target_root.as_path() {
                        self.agent_navigation.cancel();
                        self.terminals.status =
                            "Cannot switch Agent workspace; save your draft first".into();
                        cx.notify();
                        return;
                    }
                    self.agent_navigation.begin(notice, source);
                    cx.notify();
                }
                Err(_) if self.mcp_host_workspaces.is_empty() => {
                    if self.runtime_bridge.is_none() {
                        self.runtime_bridge = RuntimeCliBridge::discover().ok();
                    }
                    if self.runtime_bridge.is_some() && self.agent_navigation.retry(notice) {
                        self.refresh_mcp_host_workspaces(cx);
                    } else {
                        self.agent_navigation.cancel();
                        self.terminals.status =
                            "Cannot verify the registered Agent Workspace from Host".into();
                        cx.notify();
                    }
                }
                Err(error) => {
                    self.agent_navigation.cancel();
                    self.terminals.status =
                        format!("Cannot navigate to registered Agent workspace: {error}");
                    cx.notify();
                }
            }
            return;
        }

        if !self.terminals.tabs.iter().any(|tab| {
            tab.handle == notice.session_id
                && tab.workspace_id == notice.workspace_id
                && tab.tab_id == notice.tab_id
        }) {
            // Open only a local view of an existing, authenticated Host PTY.
            // This never starts a Shell, Agent or new provider Session.
            self.select_terminal(notice.session_id.clone(), cx);
            self.sync_mixed_tabs(cx);
        }
        // Plain Terminal rows use exactly the same workspace navigation,
        // without treating a shell as an Agent notification/history target.
        if source == AgentNavigationSource::Sidebar && notice.agent_type == "terminal" {
            if let Some(identity) = self
                .terminals
                .tabs
                .iter()
                .enumerate()
                .find(|(_, tab)| {
                    tab.handle == notice.session_id
                        && tab.workspace_id == notice.workspace_id
                        && tab.tab_id == notice.tab_id
                })
                .and_then(|(index, _)| self.terminals.context_target_at(index))
                .map(WorkbenchTabIdentity::Host)
            {
                self.agent_navigation.reset_retries();
                self.focus_mixed_tab(&identity, window, cx);
                self.global_agent_maximized = false;
                cx.notify();
            } else {
                self.agent_navigation.cancel();
                self.terminals.status = "Terminal Tab no longer available".into();
                cx.notify();
            }
            return;
        }
        let target = validated_agent_navigation_pane_target(
            &notice,
            &self.terminals.sessions,
            &self.mixed_tabs,
            &self.mixed_panes,
        );
        if let Some((id, _pane)) = target {
            let from_history = source == AgentNavigationSource::History;
            self.agent_navigation.reset_retries();
            self.focus_mixed_tab(&id, window, cx);
            let original_pane_active = [PaneSlot::Primary, PaneSlot::Secondary]
                .into_iter()
                .any(|pane| self.mixed_panes.active_in(pane) == Some(&id));
            let selected_exact = exact_navigation_focus_matches(
                &notice,
                self.terminals.active().and_then(|tab| {
                    self.terminals
                        .sessions
                        .iter()
                        .find(|session| session.handle == tab.handle)
                }),
                original_pane_active,
            );
            if selected_exact {
                // Close the fullscreen Dashboard only after the exact Host
                // Session and original Pane/Tab were successfully selected.
                // Failed navigation must preserve the user's Agent cards or
                // historical search results for safe retry and diagnosis.
                if self.global_agent_maximized {
                    self.global_agent_maximized = false;
                }
                if from_history {
                    self.global_agent_history_open = false;
                    self.global_agent_history_status =
                        "Opened original verified Agent Tab; no Agent started".into();
                }
                cx.notify();
            } else {
                self.terminals.status =
                    "Agent Host Tab could not be focused; history results preserved".into();
                cx.notify();
            }
        } else {
            self.agent_navigation.cancel();
            self.terminals.status = "Agent Host tab is no longer available".into();
            cx.notify();
        }
    }
    fn pump_native_terminal_stream(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let osc52_target = if self.native_settings.terminal_allow_osc52_clipboard
            && !self.native_osc52_busy
            && self.native_settings_error.is_none()
            && window.is_window_active()
            && self.workbench_shortcut_ready(window, cx)
            && self.terminals.view_mode == TerminalViewMode::Screen
        {
            let pane = self.mixed_panes.focused_pane();
            let focused = match pane {
                PaneSlot::Primary => {
                    self.terminal_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                        || self.terminal_keyboard_focus.is_focused(window)
                }
                PaneSlot::Secondary => {
                    self.secondary_terminal_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                        || self.secondary_terminal_keyboard_focus.is_focused(window)
                }
            };
            if focused {
                self.terminal_tool_target(pane)
            } else {
                None
            }
        } else {
            None
        };
        let osc52_index = osc52_target
            .as_ref()
            .and_then(|target| self.terminals.index_for_context(target));
        self.terminals.invalidate_osc52_except(osc52_index);
        let live_views: Vec<_> = self
            .terminals
            .tabs
            .iter()
            .map(|tab| (tab.handle.clone(), tab.view_generation()))
            .collect();
        if live_views != self.terminal_stream_view_snapshot {
            if terminal_stream_views_need_restart(&self.terminal_stream_view_snapshot, &live_views)
            {
                // A tab was closed or its Host identity was recycled. Drop
                // stale leases before reopening. Merely adding/reordering
                // tabs must NOT replay every other Agent's history.
                self.detached_resize_stream_lost();
                self.composer_stream_lost(cx);
                self.terminal_stream = None;
                self.terminals.prepare_stream_reconnect();
                self.terminal_stream_retry.recovered(Instant::now());
            }
            self.terminal_stream_view_snapshot = live_views;
        }
        let mut visible = Vec::new();
        if let Some(tab) = self.terminals.active() {
            if tab.running {
                visible.push((
                    tab.handle.clone(),
                    tab.workspace_id.clone(),
                    tab.tab_id.clone(),
                ));
            }
        }
        let split_index = if self.mixed_panes.has_secondary() {
            self.mixed_panes
                .background_host_target()
                .and_then(|target| self.terminals.index_for_context(target))
        } else {
            self.terminal_panes.secondary_index(&self.terminals)
        };
        if let Some(tab) = split_index.and_then(|index| self.terminals.tabs.get(index)) {
            if tab.running && !visible.iter().any(|(id, _, _)| id == &tab.handle) {
                visible.push((
                    tab.handle.clone(),
                    tab.workspace_id.clone(),
                    tab.tab_id.clone(),
                ));
            }
        }
        // A detached viewport uses the same existing observed stream as the
        // main workbench. Keep its PTY subscribed without a second decoder.
        if let Some(index) = self.detached_index() {
            if let Some(tab) = self.terminals.tabs.get(index).filter(|tab| tab.running) {
                if !visible.iter().any(|(id, _, _)| id == &tab.handle) {
                    visible.push((
                        tab.handle.clone(),
                        tab.workspace_id.clone(),
                        tab.tab_id.clone(),
                    ));
                }
            }
        }
        // Protect every displayed view, even if its worker stopped while
        // hidden. The shared stream is recycled as one batch only after
        // pending interactive receipts have drained.
        let mut protected = visible
            .iter()
            .map(|(handle, _, _)| handle.clone())
            .collect::<Vec<_>>();
        for index in [
            self.terminals.active_tab,
            split_index,
            self.detached_index(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(tab) = self.terminals.tabs.get(index) {
                if !protected.contains(&tab.handle) {
                    protected.push(tab.handle.clone());
                }
            }
        }
        if self
            .terminals
            .prepare_visible_buffers(&protected, Instant::now())
        {
            cx.notify();
        }
        let memory_mb = self
            .settings_extra_values
            .get("terminal.bufferBudgetMegabytes")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(alera_core::desktop_settings_contract::DEFAULT_TERMINAL_MEMORY_BUDGET_MB)
            .min(4096);
        let budget_bytes = memory_mb.saturating_mul(1024 * 1024).min(usize::MAX as u64) as usize;
        if !self.terminal_key_sending
            && self.terminal_key_queue.is_empty()
            && self.main_terminal_resize_inflight.is_empty()
            && self
                .terminal_stream
                .as_ref()
                .is_none_or(|stream| stream.can_recycle_for_buffer_budget())
            && self
                .terminals
                .enforce_buffer_budget(budget_bytes, &protected)
                > 0
        {
            // The CLI sidecar has no per-lease unobserve command. Drop the
            // old observer connection, never terminate its Host PTYs.
            // Intact visible grids keep their validated resume cursors.
            self.terminal_stream = None;
            self.terminals.prepare_stream_reconnect();
            self.terminal_stream_retry.recovered(Instant::now());
            self.detached_resize_stream_lost();
            self.composer_stream_lost(cx);
            cx.notify();
        }
        // Even when a newly restarted Host temporarily reports zero live
        // sessions, display-only Native tabs may still have valid persistent
        // PTY Workers. Allow a private recover-only stream for those tabs;
        // it cannot mint a Shell or authorize input from a stale listing.
        if visible.is_empty() && self.terminals.tabs.is_empty() && self.terminal_stream.is_none() {
            return;
        }
        if (!visible.is_empty() || !self.terminals.tabs.is_empty())
            && self.terminal_stream.is_none()
            && self.terminal_stream_retry.can_attempt(Instant::now())
        {
            if let Some(cli) = self.runtime_bridge.as_ref() {
                match NativeTerminalStreamBridge::start_with_signal(
                    cli,
                    self.terminal_output_signal.clone(),
                ) {
                    Ok(bridge) => self.terminal_stream = Some(bridge),
                    Err(_) => self.terminal_stream_retry.failed(Instant::now()),
                }
            }
        }
        let Some(stream) = self.terminal_stream.as_mut() else {
            return;
        };
        // Restore only the Host Session map for inactive previews, without
        // subscribing background TUI output. A visible Terminal uses the
        // normal authenticated observe + VT snapshot path below.
        for tab in &self.terminals.tabs {
            if !visible.iter().any(|(id, _, _)| id == &tab.handle) {
                stream.ensure_recovering(&tab.handle, &tab.workspace_id, &tab.tab_id);
            }
        }
        for (session_id, workspace_id, tab_id) in &visible {
            let cursor = self
                .terminals
                .tabs
                .iter()
                .find(|tab| {
                    &tab.handle == session_id
                        && &tab.workspace_id == workspace_id
                        && &tab.tab_id == tab_id
                })
                .and_then(|tab| tab.retained_stream_resume_cursor());
            stream.ensure_observing_with_cursor(session_id, workspace_id, tab_id, cursor);
        }
        let updates = stream.poll_updates();
        #[cfg(debug_assertions)]
        let isolated_update_count = updates.len();
        let parse_started = Instant::now();
        let mut parsed_bytes = 0;
        let mut repaint = false;
        let mut disconnected = false;
        let mut unsafe_delta = false;
        for update in updates {
            match update {
                StreamViewUpdate::RecoveryReady {
                    session_id,
                    workspace_id,
                    tab_id,
                } => {
                    // Only this still-open, same-workspace preview can
                    // authorize an inventory refresh after Host recovery.
                    // Do not mark a tab running or send input on the basis
                    // of the private recovery reply alone.
                    if self.terminals.tabs.iter().any(|tab| {
                        tab.handle == session_id
                            && tab.workspace_id == workspace_id
                            && tab.tab_id == tab_id
                    }) {
                        self.refresh_terminals(cx);
                    }
                }
                StreamViewUpdate::Snapshot {
                    identity,
                    bytes,
                    cursor,
                    rows,
                    cols,
                } => {
                    if self.terminals.stage_stream_snapshot(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                        cursor,
                        rows,
                        cols,
                        &bytes,
                    ) {
                        parsed_bytes += bytes.len();
                    }
                }
                StreamViewUpdate::SnapshotComplete { identity } => {
                    if self.terminals.finish_stream_snapshot(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                    ) {
                        self.terminal_stream_retry.recovered(Instant::now());
                        // Present the entire reconstructed terminal in one
                        // frame, not the initial Host history line by line.
                        repaint = true;
                    }
                }
                StreamViewUpdate::Resumed {
                    identity,
                    from_cursor,
                    rows,
                    cols,
                } => {
                    if !self.terminals.resume_stream_delta(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                        from_cursor,
                        rows,
                        cols,
                    ) {
                        // No queued delta bytes may touch a changed emulator.
                        unsafe_delta = true;
                        disconnected = true;
                        break;
                    }
                    self.terminal_stream_retry.recovered(Instant::now());
                    repaint = true;
                }
                StreamViewUpdate::Output {
                    identity,
                    bytes,
                    clipboard_live,
                } => {
                    let allow = clipboard_live
                        && osc52_target.as_ref().is_some_and(|target| {
                            target.handle == identity.session_id
                                && target.workspace_id() == identity.workspace_id
                                && target.tab_id() == identity.tab_id
                                && self.terminals.context_target_is_live(target)
                        });
                    let (applied, clipboard) = self.terminals.apply_stream_output_with_clipboard(
                        &identity.session_id,
                        &identity.workspace_id,
                        &identity.tab_id,
                        &bytes,
                        allow,
                    );
                    if applied {
                        if let Some(text) = clipboard {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                        }
                        parsed_bytes += bytes.len();
                        self.terminal_poll_cadence.record_activity(Instant::now());
                        // Output behind an Editor tab changes nothing on
                        // screen; opening the terminal draws its latest grid.
                        if self.terminal_view_in_front() {
                            self.terminal_poll_cadence
                                .record_visible_output(Instant::now());
                        }
                    }
                }
                StreamViewUpdate::AgentPresenceChanged { changes } => {
                    // Strict redacted Host status event, not a PTY update.
                    self.agent_activity.refresh_soon();
                    self.agent_presence_event_generation =
                        self.agent_presence_event_generation.wrapping_add(1);
                    if let Some(changes) = changes {
                        // Agent Context strings are intentionally removed by
                        // the status-only sidecar. On genuine content updates,
                        // fetch fresh private text from the authenticated Host
                        // without polling for every tool event.
                        let needs_context_refresh = changes.iter().any(|change| {
                            change.context_changed
                                && self.terminals.sessions.iter().any(|session| {
                                    session.running
                                        && session.handle == change.session_id
                                        && session.workspace_id == change.workspace_id
                                        && session.tab_id == change.tab_id
                                        && (session.agent_type.is_none()
                                            || session.agent_type.as_deref()
                                                == change.agent_type.as_deref())
                                })
                        });
                        if self.terminals.apply_agent_presence_changes(&changes) {
                            self.mixed_tabs
                                .refresh_agent_statuses(&self.terminals.sessions);
                            self.observe_agent_notification_status();
                            repaint = true;
                        }
                        if needs_context_refresh {
                            self.refresh_terminals(cx);
                        }
                        // Never auto-attach or create any Host session on
                        // account of an unrecognized/recycled event.
                    } else {
                        // Older Hosts publish invalidation without deltas.
                        self.refresh_terminals(cx);
                    }
                }
                StreamViewUpdate::ComposerReceipt {
                    request_id,
                    identity,
                    accepted,
                } => {
                    self.apply_composer_receipt(request_id, &identity, accepted, cx);
                    repaint = true;
                }
                StreamViewUpdate::ViewportResize {
                    request_id,
                    identity,
                    outcome,
                } => {
                    repaint |= self.apply_detached_viewport_receipt(request_id, &identity, outcome);
                }
                StreamViewUpdate::DriverChanged {
                    session_id,
                    mobile_device,
                    dims,
                } => {
                    self.apply_terminal_driver_change(&session_id, mobile_device, dims);
                    repaint = true;
                }
                StreamViewUpdate::DriverList(drivers) => {
                    self.terminal_drivers.replace_all(drivers);
                    repaint = true;
                }
                StreamViewUpdate::ReclaimReceipt {
                    session_id,
                    accepted,
                } => {
                    if !accepted && self.terminal_drivers.is_mobile_driven(&session_id) {
                        self.report_reclaim_failure(cx);
                    }
                }
                StreamViewUpdate::Failed(reason) => {
                    // A resync, failed lease, or refused input invalidates
                    // incremental output. Rehydrate from retained Host
                    // scrollback instead of keeping the broken stream alive.
                    disconnected = true;
                    unsafe_delta = true;
                    self.terminals.status =
                        format!("Terminal stream: {reason}; switching to CLI read fallback");
                    repaint = true;
                }
                StreamViewUpdate::Disconnected => {
                    disconnected = true;
                    self.terminals.status =
                        "Terminal stream disconnected; using existing CLI polling".into();
                    repaint = true;
                }
            }
        }
        if let Some(stream) = self.terminal_stream.as_mut() {
            stream.note_ui_parse(parsed_bytes, parse_started.elapsed());
        }
        if disconnected {
            self.agent_notification_delivery.on_host_reconnected();
            self.detached_resize_stream_lost();
            self.composer_stream_lost(cx);
            self.terminal_stream = None;
            self.terminal_drivers.clear();
            if unsafe_delta {
                self.terminals.invalidate_stream_observers();
                self.terminals.status =
                    "Terminal stream could not safely resume; using existing CLI polling".into();
                repaint = true;
            } else {
                self.terminals.prepare_stream_reconnect();
            }
            self.terminal_stream_retry.failed(Instant::now());
        }
        #[cfg(debug_assertions)]
        if std::env::var_os("ALERA_GPUI_ISOLATED_STREAM_DIAGNOSTICS").is_some() {
            use std::sync::atomic::{AtomicU64, Ordering};
            static LAST_REPORTED: AtomicU64 = AtomicU64::new(0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if LAST_REPORTED.fetch_max(now, Ordering::Relaxed) < now {
                let (queued, active, pending) = self
                    .terminal_stream
                    .as_ref()
                    .map(|stream| stream.isolated_diagnostic_queues())
                    .unwrap_or((0, 0, 0));
                let tabs = self
                    .terminals
                    .tabs
                    .iter()
                    .map(|tab| (tab.next_cursor.unwrap_or(0), tab.running))
                    .collect::<Vec<_>>();
                eprintln!(
                    "GPUI_STREAM_DIAG clock={now} stream={} updates={} bytes={} q={} active={} pending={} tabs={tabs:?}",
                    self.terminal_stream.is_some(), isolated_update_count,
                    parsed_bytes, queued, active, pending,
                );
            }
        }
        // The local optimized candidate can prove that a real themed
        // native frame reached the grid, not merely that the DLL loaded.
        // Release acceptance requires an explicit bounded fixture marker
        // and emits only numeric counters and a Boolean marker match.
        #[cfg(all(
            feature = "ghostty-vt-experiment",
            any(debug_assertions, feature = "ghostty-vt-default-preview")
        ))]
        if std::env::var_os("ALERA_GPUI_ISOLATED_STREAM_DIAGNOSTICS").is_some() {
            use std::sync::atomic::{AtomicU64, Ordering};
            static LAST_GHOSTTY_REPORT: AtomicU64 = AtomicU64::new(0);
            let marker = std::env::var("ALERA_GPUI_ISOLATED_GHOSTTY_MARKER")
                .ok()
                .filter(|s| {
                    s.starts_with("GHOSTTY_PROBE_")
                        && s.len() <= 64
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                });
            if cfg!(debug_assertions) || marker.is_some() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                if LAST_GHOSTTY_REPORT.fetch_max(now, Ordering::Relaxed) < now {
                    if let Some(index) = self.terminal_index_in_pane(PaneSlot::Primary) {
                        if let Some(tab) = self.terminals.tabs.get(index) {
                            let ready =
                                self.terminals
                                    .context_target_at(index)
                                    .is_some_and(|target| {
                                        self.terminals.observed_screen_ready(&target)
                                    });
                            let frames = tab.screen.ghostty_projected_frames();
                            let visible_marker = marker
                                .as_ref()
                                .is_some_and(|s| tab.screen.contents().contains(s));
                            let native = tab.screen.ghostty_input_epoch().is_some();
                            eprintln!("GPUI_GHOSTTY_DIAG cursor={} native={} ready={} frames={} marker={} alternate={}",tab.next_cursor.unwrap_or(0),u8::from(native),u8::from(ready),frames,u8::from(visible_marker),u8::from(tab.screen.alternate_screen()));
                        }
                    }
                    // Explicit debug-only split fixture. Both counters come
                    // from distinct pane-owned, themed grid projections.
                    // Never report a hidden Tab as a second viewport or log
                    // the actual PTY content or Host identity.
                    #[cfg(debug_assertions)]
                    if std::env::var_os("ALERA_GPUI_ISOLATED_DUAL_GHOSTTY").is_some()
                        && self.center_view == CenterView::Terminal
                        && self.mixed_panes.has_secondary()
                    {
                        if let (Some(a), Some(b), Some(marker)) = (
                            self.terminal_index_in_pane(PaneSlot::Primary),
                            self.terminal_index_in_pane(PaneSlot::Secondary),
                            marker.as_ref(),
                        ) {
                            if a != b {
                                let pane = |index: usize, own: &str, other: &str| {
                                    let tab = &self.terminals.tabs[index];
                                    let ready =
                                        self.terminals.context_target_at(index).is_some_and(
                                            |target| self.terminals.observed_screen_ready(&target),
                                        );
                                    let contents = tab.screen.contents();
                                    (
                                        tab.next_cursor.unwrap_or(0),
                                        tab.screen.ghostty_input_epoch().is_some(),
                                        ready,
                                        tab.screen.ghostty_projected_frames(),
                                        contents.contains(own),
                                        contents.contains(other),
                                        tab.screen.alternate_screen(),
                                    )
                                };
                                let first = format!("{marker}_P0");
                                let second = format!("{marker}_P1");
                                eprintln!(
                                    "GPUI_GHOSTTY_DUAL primary={:?} secondary={:?}",
                                    pane(a, first.as_str(), second.as_str()),
                                    pane(b, second.as_str(), first.as_str())
                                );
                            }
                        }
                    }
                }
            }
        }
        let now = Instant::now();
        let mut waits_for_update = false;
        for tab in &mut self.terminals.tabs {
            waits_for_update |= tab.screen.synchronized_update_pending(now);
        }
        waits_for_update &= self.terminal_poll_cadence.may_wait_for_screen_update(now);
        if repaint
            || !waits_for_update
                && self
                    .terminal_poll_cadence
                    .output_paint_wait(now, self.terminal_output_fps())
                    .is_some_and(|wait| wait.is_zero())
        {
            self.terminal_poll_cadence.record_paint(now);
            cx.notify();
        }
        if !self.terminal_key_sending && !self.terminal_key_queue.is_empty() {
            self.flush_terminal_key_queue(cx);
        }
    }

    fn terminal_output_fps(&self) -> u64 {
        self.settings_extra_values
            .get("terminal.outputRefreshFps")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(alera_core::desktop_settings_contract::DEFAULT_OUTPUT_REFRESH_FPS)
    }

    /// Any pane, split or detached window that can show live terminal output.
    fn terminal_view_in_front(&self) -> bool {
        self.center_view == CenterView::Terminal
            || self.mixed_panes.has_secondary()
                && [PaneSlot::Primary, PaneSlot::Secondary]
                    .into_iter()
                    .any(|pane| {
                        matches!(
                            self.mixed_panes.active_in(pane),
                            Some(WorkbenchTabIdentity::Host(_))
                        )
                    })
            || self.detached_index().is_some()
    }

    fn start_terminal_polling(
        &mut self,
        terminal_window: gpui::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        // File watcher callbacks wake immediately; active semantic stamps
        // retain their atomic check cadence and external files keep a slow
        // fallback without waking the Git scan every 250ms.
        let git_wake = self.git_watch_signal.clone();
        cx.spawn(async move |view, cx| {
            let mut last_pump = None;
            let mut pump_requested = false;
            loop {
                if !pump_requested {
                    let delay = view
                        .update(cx, |view, _| {
                            workbench_idle_timers::git_watch_fallback_delay(
                                view.semantic_navigation.freshness.is_some(),
                            )
                        })
                        .unwrap_or(Duration::from_secs(2));
                    if git_wake
                        .raised_or(cx.background_executor().timer(delay))
                        .await
                    {
                        if view
                            .update(cx, |view, _| {
                                if let Some(watch) = view.git_watch_service.as_mut() {
                                    watch.observe_events(Instant::now());
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    pump_requested = true;
                }
                let (now, debounce_delay) = match view.update(cx, |view, _| {
                    let now = Instant::now();
                    let debounce_delay = view
                        .git_watch_service
                        .as_ref()
                        .and_then(|watch| watch.next_wake_delay(now));
                    (now, debounce_delay)
                }) {
                    Ok(deadlines) => deadlines,
                    Err(_) => break,
                };
                if let Some(wait) = workbench_idle_timers::git_pump_wait(
                    now,
                    last_pump,
                    debounce_delay,
                )
                .filter(|wait| !wait.is_zero())
                {
                    if git_wake
                        .raised_or(cx.background_executor().timer(wait))
                        .await
                    {
                        if view
                            .update(cx, |view, _| {
                                if let Some(watch) = view.git_watch_service.as_mut() {
                                    watch.observe_events(Instant::now());
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }
                }
                if view.update(cx, |view, cx| view.pump_git_watch(cx)).is_err() {
                    break;
                }
                last_pump = Some(Instant::now());
                pump_requested = view
                    .update(cx, |view, _| {
                        view.git_watch_service
                            .as_ref()
                            .and_then(|watch| watch.next_wake_delay(Instant::now()))
                            .is_some()
                    })
                    .unwrap_or(false);
            }
        })
        .detach();
        // Native Host push uses the local Output Refresh FPS during activity.
        // Idle and hidden views back off; legacy reads keep their adaptive
        // 100/350/1500ms request gate.
        // One lifecycle-bound timer, never one timer per Terminal tab.
        let output = self.terminal_output_signal.clone();
        cx.spawn(async move |view, cx| {
            let mut wake = (TerminalPollCadence::WAKE_INTERVAL, true);
            let mut last_pump = Instant::now();
            loop {
                let timer = cx.background_executor().timer(wake.0);
                if wake.1 {
                    output.raised_or(timer).await
                } else {
                    timer.await
                }
                // Leave the UI thread time for input and drawing in a flood.
                let gap = TerminalPollCadence::BACKLOG_INTERVAL.saturating_sub(last_pump.elapsed());
                if !gap.is_zero() {
                    cx.background_executor().timer(gap).await;
                }
                let next = terminal_window.update(cx, |_, window, cx| {
                    view.update(cx, |view, cx| {
                        view.pump_native_terminal_stream(window, cx);
                        let foreground = view.terminal_view_in_front();
                        let fps = view.terminal_output_fps();
                        let now = Instant::now();
                        let mut next_wake = view.terminal_poll_cadence.workbench_wake_interval(
                            now,
                            view.terminal_stream.is_some(),
                            foreground,
                            !view.terminals.tabs.is_empty(),
                            fps,
                        );
                        let backlog = view
                            .terminal_stream
                            .as_ref()
                            .is_some_and(NativeTerminalStreamBridge::has_backlog);
                        if backlog {
                            next_wake = TerminalPollCadence::BACKLOG_INTERVAL;
                        } else if let Some(wait) =
                            view.terminal_poll_cadence.output_paint_wait(now, fps)
                        {
                            next_wake =
                                next_wake.min(wait.max(TerminalPollCadence::BACKLOG_INTERVAL));
                        }
                        let next_wake = (next_wake, foreground && !backlog);
                        if (view.terminals.active_ticket().is_none()
                            && view.mixed_panes.background_host_target().is_none())
                            || !view
                                .terminal_poll_cadence
                                .is_due(Instant::now(), foreground)
                            || !view.terminal_poll.tick()
                        {
                            return next_wake;
                        }
                        view.refresh_terminal_output(cx);
                        view.refresh_terminal_split_output(cx);
                        next_wake
                    })
                });
                last_pump = Instant::now();
                match next {
                    Ok(Ok(next)) => wake = next,
                    _ => break,
                }
            }
        })
        .detach();
        // Viewport probes wake this driver only for new geometry. One 300ms
        // quiet deadline preserves the resize debounce; detached requests
        // keep one bounded acknowledgement timeout while they are pending.
        let resize_wake = self.terminal_resize_signal.clone();
        cx.spawn(async move |view, cx| loop {
            let deadline = match view.update(cx, |view, _| {
                let now = Instant::now();
                let main_deadline = view
                    .terminal_auto_resize
                    .next_wake_deadline(&view.main_terminal_resize_inflight)
                    .map(|deadline| {
                        if view.runtime_bridge.is_some() || deadline > now {
                            deadline
                        } else {
                            now + Duration::from_secs(1)
                        }
                    });
                let detached_deadline = view.detached_viewport_resize_deadline(now);
                workbench_idle_timers::next_deadline_delay(
                    now,
                    [main_deadline, detached_deadline],
                )
            }) {
                Ok(deadline) => deadline,
                Err(_) => break,
            };
            let signaled = if let Some(wait) = deadline {
                resize_wake
                    .raised_or(cx.background_executor().timer(wait))
                    .await
            } else {
                resize_wake.raised().await;
                true
            };
            if signaled {
                if view
                    .update(cx, |view, _| view.observe_auto_terminal_viewports())
                    .is_err()
                {
                    break;
                }
                continue;
            }
            if view.update(cx, |view, cx| view.flush_auto_terminal_resizes(cx)).is_err() {
                break;
            }
        })
        .detach();
        // Keep this deadline owner at 1.5s: it drains the legacy MCP event
        // receiver, advances the terminal-create timeout, and checks shared
        // Host state whose owners expose no change signal. Each Host read or
        // redraw below is still guarded by its own due/active state.
        cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            if view
                .update(cx, |view, cx| {
                    view.terminal_tick = view.terminal_tick.wrapping_add(1);
                    view.poll_native_mcp_commands(cx);
                    if view.scratch_tabs_last_refresh.elapsed() >= Duration::from_secs(5) {
                        view.scratch_tabs_last_refresh = Instant::now();
                        view.refresh_shared_scratch_tabs(terminal_window, cx);
                    }
                    // Classic and GPUI may remain open simultaneously.
                    // Poll a narrow six-field Host snapshot off the UI
                    // thread: fast while Settings is open, bounded otherwise.
                    let settings_refresh_secs =
                        alera_gpui_desktop::agent_quota::shared_quota_pin_poll_seconds(
                            view.settings_section.is_some(), view.status_bar.read(cx).quota_surface_visible(),
                        );
                    if view.settings_shared_last_refresh.elapsed()
                        >= Duration::from_secs(settings_refresh_secs)
                    {
                        view.refresh_shared_desktop_settings(cx);
                    }
                    let hook_refresh_secs =
                        if view.settings_section.is_some() { 3 } else { 15 };
                    if !view.agent_hook_switches_loading
                        && view.agent_hook_switches_last_refresh.elapsed()
                            >= Duration::from_secs(hook_refresh_secs)
                    {
                        view.refresh_agent_hook_switches(cx);
                    }
                    view.poll_status_bar(cx);
                    view.poll_shared_git_favorites_if_due(cx);
                    if view.native_settings.editor_autosave_enabled {
                        let debounce = view.settings_extra_values
                            .get("editor.autosaveDelaySeconds")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(1);
                        for editor in view.all_editor_owners() {
                            editor.update(cx, |editor, cx| editor.autosave_if_idle(debounce, cx));
                        }
                    }
                    if view.native_settings.auto_git_fetch_enabled
                        && view.last_auto_git_fetch.elapsed()
                            >= Duration::from_secs(view.native_settings.auto_git_fetch_interval_minutes * 60)
                        && !view.git_action_busy
                        && !view.mcp_workspace_create_busy
                        && !view.worktree_busy
                    {
                        view.last_auto_git_fetch = Instant::now();
                        view.run_git_action(GitUiAction::Fetch, cx);
                    }
                    if view.terminal_tick % 20 == 1 && view.mcp_ui_bridge.is_none() {
                        view.connect_mcp_ui_bridge(cx);
                    }
                    view.maybe_open_initial_workspace_terminal(cx);
                    match view.terminal_create_flow.tick() {
                        TerminalCreateTick::RefreshSessions => {
                            // Retry only authenticated Host session listing.
                            // Never call terminal.create again from a timer.
                            view.refresh_terminals(cx);
                        }
                        TerminalCreateTick::TimedOut => {
                            view.terminals.status =
                                "Host confirmation timed out after 30s. Retry checking or Cancel; the PTY may still exist"
                                    .into();
                            cx.notify();
                        }
                        TerminalCreateTick::None => {}
                    }
                    view.drain_queued_terminal_creates(false, cx);
                    if alera_gpui_desktop::terminal::agent_presence_refresh_due(
                        view.terminal_tick,
                        &view.terminals.sessions,
                    ) {
                        view.refresh_terminals(cx);
                    }
                    view.flush_agent_notification_delivery(cx);
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = crate::native_ui_language::ui_locale(cx);
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let _render_timer =
            native_render_metrics::timer(native_render_metrics::Cost::WorkbenchRender);
        self.watch_management_windows(window, cx);
        self.ensure_management_panel(cx);
        self.sync_mixed_tabs(cx);
        self.follow_shown_place(cx);
        self.sync_bot_tabs(cx);
        self.sync_bot_dialog(window, cx);
        self.show_pending_toasts(cx);
        self.ask_forced_branch_deletion(window, cx);
        if std::mem::take(&mut self.git_open_resolver_pending) {
            let owner = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    let target = view
                        .git_snapshot
                        .as_ref()
                        .map(|snapshot| snapshot.branch.clone());
                    view.open_merge_conflict_resolution_dialog(None, target, window, cx);
                });
            });
        }
        if let Some((epoch, notice)) = self.agent_navigation.take_deferred() {
            // Toast clicks and historical Host lookups share this queued
            // identity-only navigation. Resolve it on GPUI's actual Window
            // context and verify the Host again before focusing anything.
            let owner = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                if let Some(workbench) = owner.upgrade() {
                    workbench.update(cx, |view, cx| {
                        if view.agent_navigation.is_current(epoch) {
                            view.activate_agent_target(notice, window, cx);
                        }
                    });
                }
            });
        }
        if self.settings_section.is_some() && !self.settings_kit_dialog_open {
            // MCP open_settings has no Window parameter. Defer Kit overlay
            // creation until after the Workbench render to avoid re-entering
            // the Root while it is painting this Workbench.
            self.settings_kit_dialog_open = true;
            let owner = cx.entity().downgrade();
            window.defer(cx, move |window, cx| {
                if owner
                    .upgrade()
                    .is_some_and(|entity| entity.read(cx).settings_section.is_some())
                {
                    // MCP Settings can replace a live Quick Open / file dialog.
                    // Close the previous Kit layer so its stale content never
                    // reappears when Settings is dismissed.
                    if window.has_active_dialog(cx) {
                        window.close_all_dialogs(cx);
                    }
                    Workbench::open_kit_native_settings_dialog(owner, window, cx);
                }
            });
        }
        // Classic and GPUI read the same Host preference. Repaint the
        // existing screen with its palette; never reset PTY/VT state here.
        let terminal_theme =
            alera_gpui_desktop::terminal::terminal_theme_from_shared(&self.settings_extra_values);
        let terminal_theme_bg = terminal_theme.background;
        let terminal_theme_fg = terminal_theme.foreground;
        let terminal_theme_selection = terminal_theme.selection;
        let terminal_font_size = self.native_settings.terminal_font_size as f32;
        let terminal_font_family = self
            .settings_extra_values
            .get("terminal.fontFamily")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("JetBrains Mono")
            .to_owned();
        let terminal_line_height = self
            .settings_extra_values
            .get("terminal.lineHeight")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(1.3) as f32;
        let terminal_appearance = alera_gpui_desktop::terminal::TerminalGridAppearance::from_shared(
            &self.settings_extra_values,
        );
        let can_blink = terminal_appearance.cursor_blink
            && terminal_appearance.cursor_opacity > 0.0
            && window.is_window_active()
            && self.center_view == CenterView::Terminal
            && self.terminals.view_mode == TerminalViewMode::Screen
            && !self.global_agent_maximized
            && !self.bot_chat_visible()
            && self.workbench_shortcut_ready(window, cx);
        let primary_blinks = can_blink
            && (self
                .terminal_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
                || self.terminal_keyboard_focus.is_focused(window));
        let secondary_blinks = can_blink
            && (self
                .secondary_terminal_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
                || self.secondary_terminal_keyboard_focus.is_focused(window));
        let blink_phase =
            self.terminal_cursor_blink
                .phase(primary_blinks || secondary_blinks, cx, |view| {
                    &mut view.terminal_cursor_blink
                });
        let primary_cursor = terminal_appearance.cursor(!primary_blinks || blink_phase);
        let secondary_cursor = terminal_appearance.cursor(!secondary_blinks || blink_phase);
        let terminal_cell_width_px = native_terminal_grid_ui::cell_width(
            window,
            &terminal_font_family,
            terminal_font_size,
            terminal_appearance,
        );
        let terminal_row_height_px = terminal_font_size * terminal_line_height;
        let mixed_tabs = self.mixed_tabs.entries().to_vec();
        let git_original_tabs = self.git_original_tabs.entries().to_vec();
        let active_git_original = if self.git_original_active {
            self.git_original_tabs.active().cloned()
        } else {
            None
        };
        let git_original_is_active = active_git_original.is_some();
        let mixed_secondary_active = self.mixed_panes.active_in(PaneSlot::Secondary).cloned();
        let mixed_primary_active = self.mixed_panes.active_in(PaneSlot::Primary).cloned();
        // Legacy read-only original tabs occupy the primary content surface.
        // A selected mixed tab remains intact underneath and is revealed
        // again when the original closes.
        // A selected Explorer preview covers the Git tab underneath it.
        let preview_in_primary =
            self.explorer_preview_active && self.model.active_document().is_some();
        let graph_in_primary = !preview_in_primary
            && !git_original_is_active
            && mixed_primary_active == Some(WorkbenchTabIdentity::GitHistory);
        let graph_in_secondary = mixed_secondary_active == Some(WorkbenchTabIdentity::GitHistory);
        let compare_in_primary = match &mixed_primary_active {
            Some(WorkbenchTabIdentity::GitFileCompare(instance))
                if !git_original_is_active && !preview_in_primary =>
            {
                Some(*instance)
            }
            _ => None,
        };
        let compare_in_secondary = match &mixed_secondary_active {
            Some(WorkbenchTabIdentity::GitFileCompare(instance)) => Some(*instance),
            _ => None,
        };
        let working_diff_in = |active: &Option<WorkbenchTabIdentity>| match active {
            Some(WorkbenchTabIdentity::GitWorkingDiff(instance)) => Some(*instance),
            _ => None,
        };
        let working_diff_in_primary = working_diff_in(&mixed_primary_active)
            .filter(|_| !git_original_is_active && !preview_in_primary);
        let working_diff_in_secondary = working_diff_in(&mixed_secondary_active);
        let branch_range_in_primary = match &mixed_primary_active {
            Some(WorkbenchTabIdentity::GitBranchCompare(instance))
                if !git_original_is_active && !preview_in_primary =>
            {
                Some(*instance)
            }
            _ => None,
        };
        let branch_range_in_secondary = match &mixed_secondary_active {
            Some(WorkbenchTabIdentity::GitBranchCompare(instance)) => Some(*instance),
            _ => None,
        };
        let conflict_in_primary = match &mixed_primary_active {
            Some(WorkbenchTabIdentity::GitConflictCompare(instance))
                if !git_original_is_active && !preview_in_primary =>
            {
                Some(*instance)
            }
            _ => None,
        };
        let conflict_in_secondary = match &mixed_secondary_active {
            Some(WorkbenchTabIdentity::GitConflictCompare(instance)) => Some(*instance),
            _ => None,
        };
        let markdown_in = |active: &Option<WorkbenchTabIdentity>| match active {
            Some(WorkbenchTabIdentity::MarkdownPreview(instance)) => {
                self.markdown_previews.get(*instance).cloned()
            }
            _ => None,
        };
        let markdown_in_primary = markdown_in(&mixed_primary_active)
            .filter(|_| !git_original_is_active && !preview_in_primary);
        let markdown_in_secondary = markdown_in(&mixed_secondary_active);
        let web_preview_in = |active: &Option<WorkbenchTabIdentity>| match active {
            Some(WorkbenchTabIdentity::WebPreview(id)) => self.web_preview_record(id).cloned(),
            _ => None,
        };
        let web_preview_in_primary = web_preview_in(&mixed_primary_active)
            .filter(|_| !git_original_is_active && !preview_in_primary);
        let web_preview_in_secondary = web_preview_in(&mixed_secondary_active);
        let mixed_has_secondary = self.mixed_panes.has_secondary();
        // Classic shows one independent mixed Tab strip per visible pane.
        // The old single shared strip remains the unsplit fallback only.
        let mixed_primary_tabs = if mixed_has_secondary {
            self.mixed_panes
                .visible_tabs_in(PaneSlot::Primary, &mixed_tabs)
        } else {
            mixed_tabs.clone()
        };
        let mixed_secondary_tabs = self
            .mixed_panes
            .visible_tabs_in(PaneSlot::Secondary, &mixed_tabs);
        let pinned_ids = self.mixed_tabs.pinned().to_vec();
        let (primary_pinned_tabs, primary_regular_tabs) =
            self.mixed_tabs.partition_pins(mixed_primary_tabs);
        let (secondary_pinned_tabs, secondary_regular_tabs) =
            self.mixed_tabs.partition_pins(mixed_secondary_tabs);
        let primary_two_rows =
            self.native_settings.editor_two_row_tabs && !primary_pinned_tabs.is_empty();
        let secondary_two_rows =
            self.native_settings.editor_two_row_tabs && !secondary_pinned_tabs.is_empty();
        let shared_pinned_row = primary_pinned_row_visible(
            primary_two_rows,
            secondary_two_rows,
            mixed_has_secondary,
            self.mixed_panes.axis(),
        );
        // Classic only creates a second row when that pane has pinned tabs.
        // In one-row mode keep the pins ahead of the regular scrolling tabs.
        let mixed_primary_tabs = if primary_two_rows {
            primary_regular_tabs
        } else {
            primary_pinned_tabs
                .iter()
                .cloned()
                .chain(primary_regular_tabs)
                .collect()
        };
        let mixed_secondary_tabs = if secondary_two_rows {
            secondary_regular_tabs
        } else {
            secondary_pinned_tabs
                .iter()
                .cloned()
                .chain(secondary_regular_tabs)
                .collect()
        };
        // Like Classic, a newly selected tab is scrolled into view, and again
        // when the strip changes its width.
        for (strip, (tabs, active)) in self.tab_strips.iter_mut().zip([
            (&mixed_primary_tabs, &mixed_primary_active),
            (&mixed_secondary_tabs, &mixed_secondary_active),
        ]) {
            let width = strip.0.bounds().size.width;
            let shown = active.as_ref().and_then(|active| {
                tabs.iter()
                    .position(|tab| tab.identity == *active)
                    .map(|index| (active.clone(), index, width))
            });
            if strip.1 != shown {
                if let Some((_, index, _)) = &shown {
                    strip.0.scroll_to_item(*index);
                }
                strip.1 = shown;
            }
        }
        let mixed_split_horizontal = self.mixed_panes.axis() == PaneAxis::Horizontal;
        let mixed_secondary_first = self.mixed_panes.secondary_first();
        let mixed_secondary_identity = self.mixed_panes.active_in(PaneSlot::Secondary).cloned();
        let mixed_secondary_host = mixed_secondary_identity.as_ref().and_then(|id| match id {
            WorkbenchTabIdentity::Host(target) => Some(target.clone()),
            WorkbenchTabIdentity::Editor { .. }
            | WorkbenchTabIdentity::GitHistory
            | WorkbenchTabIdentity::GitFileCompare(_)
            | WorkbenchTabIdentity::GitWorkingDiff(_)
            | WorkbenchTabIdentity::GitBranchCompare(_)
            | WorkbenchTabIdentity::GitConflictCompare(_)
            | WorkbenchTabIdentity::MarkdownPreview(_)
            | WorkbenchTabIdentity::WebPreview(_) => None,
        });
        let mixed_secondary_key_target = mixed_secondary_host.clone();
        let mixed_secondary_transcript_target = mixed_secondary_host
            .clone()
            .filter(|_| self.terminals.view_mode == TerminalViewMode::Transcript);
        let mixed_secondary_vt_rows: Option<Vec<StyledRow>> =
            if self.terminals.view_mode == TerminalViewMode::Screen {
                mixed_secondary_host
                    .as_ref()
                    .and_then(|target| self.terminals.index_for_context(target))
                    .and_then(|index| self.terminals.tabs.get(index))
                    .map(|terminal| {
                        terminal.screen.styled_rows_with_cursor(
                            &terminal_theme,
                            secondary_cursor,
                            self.native_settings.terminal_show_code_block_copy_button,
                        )
                    })
                    .map(|rows| self.underline_terminal_link(PaneSlot::Secondary, rows))
            } else {
                None
            };
        let mixed_secondary_preview = mixed_secondary_identity.as_ref().and_then(|identity| {
            let tab = self
                .mixed_tabs
                .entries()
                .iter()
                .find(|tab| &tab.identity == identity)?;
            let label = tab.title.clone();
            let preview = match identity {
                WorkbenchTabIdentity::Host(target) => {
                    let index = self.terminals.index_for_context(target)?;
                    let session = self.terminals.tabs.get(index)?;
                    match self.terminals.view_mode {
                        TerminalViewMode::Screen => session.screen.contents(),
                        TerminalViewMode::Transcript => String::new(),
                    }
                }
                WorkbenchTabIdentity::GitHistory
                | WorkbenchTabIdentity::GitFileCompare(_)
                | WorkbenchTabIdentity::GitWorkingDiff(_)
                | WorkbenchTabIdentity::GitBranchCompare(_)
                | WorkbenchTabIdentity::GitConflictCompare(_)
                | WorkbenchTabIdentity::MarkdownPreview(_)
                | WorkbenchTabIdentity::WebPreview(_) => String::new(),
                WorkbenchTabIdentity::Editor {
                    editor_epoch,
                    instance,
                } => {
                    if *editor_epoch != self.editor_epoch {
                        return None;
                    }
                    self.editor_for_instance(*instance, cx)
                        .and_then(|(_, editor)| editor.read(cx).tab_content_snapshot(*instance))
                        .unwrap_or_else(|| "Editor buffer no longer available".to_owned())
                }
            };
            Some((label, preview))
        });
        let mixed_drag_generation = self.workspace_generation;
        let open_place = self.open_place_text();
        let filename = self
            .model
            .selected_path()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| tr(self.settings_menu_locale, "Welcome"));
        let content = if self.model.selected_path().is_some() {
            self.model.content().to_owned()
        } else {
            tr(self.settings_menu_locale, "Select a text file from Explorer on the right to preview or edit it.\n\nThis GPUI preview keeps project management on the left, Terminal in the center, and Explorer/Git on the right. Full terminal PTY ownership stays with Alera Runtime Host.")
        };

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
        let tabs: Vec<_> = self
            .model
            .tabs()
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| {
                self.model
                    .preview_tab_ticket(index)
                    .map(|ticket| (index, tab.title.clone(), ticket, tab.transient))
            })
            .collect();
        let active_tab = self.model.active_tab();
        let active_primary_identity = self.mixed_panes.active_in(PaneSlot::Primary);
        let primary_is_editor = matches!(
            active_primary_identity,
            Some(WorkbenchTabIdentity::Editor { .. })
        );
        // Each pane owns an independent native editor viewport and its own
        // dirty-buffer/undo owner. No shared Entity is rendered twice.
        let mixed_editor_in_secondary = mixed_has_secondary
            && matches!(
                self.mixed_panes.active_in(PaneSlot::Secondary),
                Some(WorkbenchTabIdentity::Editor { .. })
            );
        // On restart the old read-only preview owner may restore tabs before
        // any NativeEditor/Host mixed tab exists. Classic opens the selected
        // restored file, not a misleading empty Terminal behind file chips.
        let showing_explorer_preview = !git_original_is_active
            && (self.explorer_preview_active || self.mixed_tabs.entries().is_empty())
            && self.model.active_document().is_some();
        let native_document_selected = cfg!(windows)
            && showing_explorer_preview
            && self.model.active_native_document().is_some();
        let center_is_editor = if compare_in_primary.is_some()
            || branch_range_in_primary.is_some()
            || working_diff_in_primary.is_some()
            || markdown_in_primary.is_some()
        {
            false
        } else if git_original_is_active {
            true
        } else if showing_explorer_preview {
            true
        } else if active_primary_identity.is_some() {
            primary_is_editor
        } else {
            // Empty workbench fallback only; a real tab selection owns mode.
            self.center_view == CenterView::Editor
        };
        let editor = self.editor.clone();
        // A native editor draws its own file bar, in either pane.
        let show_editor_toolbar = center_is_editor
            && !git_original_is_active
            && (editor.is_none() || showing_explorer_preview);
        let secondary_native_editor = if mixed_editor_in_secondary {
            self.secondary_editor.clone()
        } else {
            None
        };
        let workspace_root = self.model.root().to_path_buf();

        let agent_inventory_current = !self.terminals.session_list_is_stale();
        // Full identity checks prevent one pane or recycled Host handle from
        // showing another Agent's private task context.
        let agent_context_selected = self
            .mixed_panes
            .active_in(self.mixed_panes.focused_pane())
            .and_then(|identity| match identity {
                WorkbenchTabIdentity::Host(target) => {
                    self.terminals.sessions.iter().find(|session| {
                        session.running
                            && session.agent_type.is_some()
                            && session.handle == target.handle
                            && session.workspace_id == target.workspace_id()
                            && session.tab_id == target.tab_id()
                    })
                }
                _ => None,
            })
            .and_then(|session| {
                session.agent_context.as_ref().map(|context| {
                    (
                        (
                            session.handle.clone(),
                            session.workspace_id.clone(),
                            session.tab_id.clone(),
                            context.conversation_id.clone(),
                        ),
                        context.clone(),
                    )
                })
            });
        let selection = agent_context_selected
            .as_ref()
            .map(|(identity, _)| identity.clone());
        if self.agent_context_selection != selection {
            self.agent_context_selection = selection;
            self.agent_context_expanded.clear();
            self.agent_context_pending.clear();
            self.agent_context_feedback = None;
        }
        let agent_context_overview = agent_context_selected.map(|(_, overview)| overview);
        // Session rows are rendered only under their registered Workspace.

        // Display live Host Agents beneath their registered Workspace, as in
        // Classic. Match the trusted Host workspace ID to the registered path;
        // never infer ownership from Agent names, branch labels or handles.
        // Keep Classic's existing opt-in summary preference, but never
        // render a second global list of sessions.
        let show_agent_task_summaries = native_agent_context_ui::task_summary_sidebar_enabled(
            self.settings_native_profile_migrated && self.settings_shared_error.is_none(),
            self.settings_extra_values
                .get("agents.showTaskSummariesInSidebar"),
        );
        let active_sidebar_session =
            if self.center_view == CenterView::Terminal && !self.global_agent_maximized {
                self.terminals.active().map(|tab| {
                    (
                        tab.handle.clone(),
                        tab.workspace_id.clone(),
                        tab.tab_id.clone(),
                    )
                })
            } else {
                None
            };
        self.sync_visible_agent_completion(active_sidebar_session.as_ref());
        self.sync_agent_activity_receipts(cx);

        let terminal_creating = self.terminal_create_flow.is_creating();

        // The primary pane renders its own Host identity, even when the
        // second pane currently owns keyboard focus. The global TerminalDock
        // selection alone cannot identify two simultaneous pane contents.
        let primary_terminal_index = if mixed_has_secondary || self.detached_host_window.is_some() {
            self.mixed_panes
                .active_in(PaneSlot::Primary)
                .and_then(|identity| match identity {
                    WorkbenchTabIdentity::Host(target) => self.terminals.index_for_context(target),
                    WorkbenchTabIdentity::Editor { .. }
                    | WorkbenchTabIdentity::GitHistory
                    | WorkbenchTabIdentity::GitFileCompare(_)
                    | WorkbenchTabIdentity::GitWorkingDiff(_)
                    | WorkbenchTabIdentity::GitBranchCompare(_)
                    | WorkbenchTabIdentity::GitConflictCompare(_)
                    | WorkbenchTabIdentity::MarkdownPreview(_)
                    | WorkbenchTabIdentity::WebPreview(_) => None,
                })
        } else {
            self.terminals.active_tab
        };
        let primary_terminal_index =
            primary_terminal_index.filter(|index| self.detached_index() != Some(*index));
        let primary_terminal =
            primary_terminal_index.and_then(|index| self.terminals.tabs.get(index));
        let primary_transcript_target =
            primary_terminal_index.and_then(|i| self.terminals.context_target_at(i));
        let terminal_secondary_output = self
            .terminal_panes
            .secondary_index(&self.terminals)
            .filter(|_| !mixed_has_secondary && self.detached_host_window.is_none())
            .and_then(|index| {
                self.terminals
                    .tabs
                    .get(index)
                    .zip(self.terminals.context_target_at(index))
            })
            .map(|(tab, target)| {
                (
                    tab.title.clone(),
                    target.clone(),
                    tab.screen.dimensions(),
                    self.terminal_line_selection
                        .as_ref()
                        .filter(|selection| selection.is_current_on_screen(&target, &tab.screen))
                        .map(|selection| {
                            (0..usize::from(tab.screen.dimensions().0))
                                .map(|row| {
                                    (selection.includes_row(row), selection.word_columns(row))
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default(),
                    match self.terminals.view_mode {
                        TerminalViewMode::Screen => Some(tab.screen.styled_rows_with_cursor(
                            &terminal_theme,
                            secondary_cursor,
                            self.native_settings.terminal_show_code_block_copy_button,
                        )),
                        TerminalViewMode::Transcript => None,
                    },
                )
            });
        let terminal_split_exists = terminal_secondary_output.is_some();
        let terminal_split_horizontal =
            self.terminal_panes.direction == TerminalSplitDirection::Horizontal;
        let has_terminal_preview = primary_terminal.is_some();
        let terminal_input = self.terminal_input.clone();
        let secondary_terminal_input = self.secondary_terminal_input.clone();
        let terminal_keyboard_focus = self.terminal_keyboard_focus.clone();
        let secondary_terminal_keyboard_focus = self.secondary_terminal_keyboard_focus.clone();
        let terminal_is_vt = self.terminals.view_mode == TerminalViewMode::Screen;
        let terminal_model_chip_visible =
            self.terminal_model_agent_target(PaneSlot::Primary).is_some();
        let terminal_model_reserved_top = if terminal_model_chip_visible {
            native_terminal_model_ui::MODEL_CHIP_RESERVED_TOP
        } else {
            0.0
        };
        let secondary_terminal_model_chip_visible =
            self.terminal_model_agent_target(PaneSlot::Secondary).is_some();
        let secondary_terminal_model_reserved_top = if secondary_terminal_model_chip_visible {
            native_terminal_model_ui::MODEL_CHIP_RESERVED_TOP
        } else {
            0.0
        };
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let terminal_rows_timer =
            native_render_metrics::timer(native_render_metrics::Cost::TerminalRows);
        let terminal_screen_rows = if terminal_is_vt {
            primary_terminal
                .map(|tab| {
                    tab.screen.styled_rows_with_cursor(
                        &terminal_theme,
                        primary_cursor,
                        self.native_settings.terminal_show_code_block_copy_button,
                    )
                })
                .map(|rows| self.underline_terminal_link(PaneSlot::Primary, rows))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        drop(terminal_rows_timer);
        let current_primary_host =
            primary_terminal_index.and_then(|index| self.terminals.context_target_at(index));
        let terminal_search_primary_rows = self.terminal_search_highlights(PaneSlot::Primary, cx);
        let terminal_search_secondary_rows =
            self.terminal_search_highlights(PaneSlot::Secondary, cx);
        let terminal_search_current = terminal_theme.search_current();
        let terminal_selected_rows = current_primary_host
            .as_ref()
            .zip(primary_terminal)
            .and_then(|(target, tab)| {
                self.terminal_line_selection
                    .as_ref()
                    .filter(|selection| selection.is_current_on_screen(target, &tab.screen))
            })
            .map(|selection| {
                (0..terminal_screen_rows.len())
                    .map(|row| (selection.includes_row(row), selection.word_columns(row)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let terminal_secondary_selected_rows = mixed_secondary_host
            .as_ref()
            .and_then(|target| {
                self.terminals
                    .index_for_context(target)
                    .and_then(|index| self.terminals.tabs.get(index))
                    .and_then(|tab| {
                        self.terminal_line_selection
                            .as_ref()
                            .filter(|selection| selection.is_current_on_screen(target, &tab.screen))
                    })
            })
            .map(|selection| {
                let count = mixed_secondary_vt_rows.as_ref().map(Vec::len).unwrap_or(0);
                (0..count)
                    .map(|row| (selection.includes_row(row), selection.word_columns(row)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        // Window geometry is only *observed* by render. The existing 1.5s
        // lifecycle poll coalesces stable changes before the Host RPC.
        // No resizing from inside GPUI's paint/layout phase.
        let viewport = window.viewport_size();
        let window_width = f32::from(viewport.width);
        let initial_context_width = if self.right_sidebar_visible {
            self.right_sidebar_width
        } else {
            PROJECTS_COLLAPSED_WIDTH
        };
        let projects_width = projects_area_width(
            self.projects_sidebar_collapsed,
            self.projects_sidebar_width,
            window_width,
            initial_context_width,
        );
        let context_expanded =
            context_sidebar_expanded(self.right_sidebar_visible, window_width, projects_width);
        let context_width = if context_expanded {
            clamp_context_sidebar_width(self.right_sidebar_width, window_width, projects_width)
        } else {
            PROJECTS_COLLAPSED_WIDTH
        };
        let content_width =
            (f32::from(viewport.width) - projects_width - context_width - RESIZE_CHROME).max(0.0);
        let split_width = mixed_has_secondary && mixed_split_horizontal;
        let split_height = mixed_has_secondary && !mixed_split_horizontal;
        let primary_width = content_width / if split_width { 2.0 } else { 1.0 };
        let show_center_git_conflict =
            !git_original_is_active && self.center_git_conflict_visible();
        let primary_covers_terminal = graph_in_primary
            || compare_in_primary.is_some()
            || branch_range_in_primary.is_some()
            || working_diff_in_primary.is_some()
            || markdown_in_primary.is_some()
            || web_preview_in_primary.is_some()
            || conflict_in_primary.is_some()
            || center_is_editor
            || show_center_git_conflict;
        // A terminal takes the paths of dropped files itself.
        let primary_opens_files = primary_covers_terminal || !has_terminal_preview;
        let secondary_opens_files = graph_in_secondary
            || conflict_in_secondary.is_some()
            || markdown_in_secondary.is_some()
            || web_preview_in_secondary.is_some()
            || working_diff_in_secondary.is_some()
            || branch_range_in_secondary.is_some()
            || compare_in_secondary.is_some()
            || secondary_native_editor.is_some();
        let primary_web_preview_visible = web_preview_in_primary.is_some()
            && !show_center_git_conflict
            && !(self.web_preview_prompt_open && self.web_preview_prompt_pane == PaneSlot::Primary)
            && conflict_in_primary.is_none()
            && !graph_in_primary
            && markdown_in_primary.is_none();
        let secondary_web_preview_visible = web_preview_in_secondary.is_some()
            && !show_center_git_conflict
            && !(self.web_preview_prompt_open && self.web_preview_prompt_pane == PaneSlot::Secondary)
            && conflict_in_secondary.is_none()
            && !graph_in_secondary
            && markdown_in_secondary.is_none();
        self.prepare_native_web_preview(
            window,
            cx,
            primary_web_preview_visible,
            secondary_web_preview_visible,
        );
        #[cfg(windows)]
        self.prepare_native_document_preview(
            native_document_selected
                && !self.global_agent_maximized
                && !self.bot_chat_visible()
                && !graph_in_primary
                && compare_in_primary.is_none()
                && branch_range_in_primary.is_none()
                && working_diff_in_primary.is_none()
                && markdown_in_primary.is_none()
                && web_preview_in_primary.is_none()
                && conflict_in_primary.is_none()
                && !show_center_git_conflict,
            window,
            cx,
        );
        let editor_toolbar_visible = show_editor_toolbar
            && !graph_in_primary
            && compare_in_primary.is_none()
            && branch_range_in_primary.is_none()
            && working_diff_in_primary.is_none()
            && markdown_in_primary.is_none()
            && web_preview_in_primary.is_none()
            && conflict_in_primary.is_none()
            && !show_center_git_conflict;
        let (primary_height, secondary_workbench_height) = mixed_pane_content_heights(
            f32::from(viewport.height),
            split_height,
            shared_pinned_row,
            secondary_two_rows,
            editor_toolbar_visible,
        );
        // The inner Terminal split further reduces the primary VT viewport.
        // Reuse these *visible* dimensions for both PTY rows and the Windows
        // IME cursor anchor; otherwise a candidate popup can cross the seam.
        let (primary_terminal_width, primary_terminal_height) = primary_inner_terminal_render_size(
            primary_width,
            primary_height,
            terminal_split_exists,
            terminal_split_horizontal,
        );
        // Keep Windows Zhuyin candidate popups beside the visible VT cursor.
        // The 1px GPUI TextInput still captures composition; only its local
        // visual anchor moves, without altering Host PTY geometry.
        let primary_ime_anchor = primary_terminal
            .and_then(|tab| {
                alera_gpui_desktop::terminal::terminal_ime_anchor_with_top_inset(
                    tab.screen.cursor(),
                    primary_terminal_width,
                    primary_terminal_height,
                    terminal_cell_width_px,
                    terminal_row_height_px,
                    terminal_appearance,
                    terminal_model_reserved_top,
                )
            })
            .unwrap_or((
                terminal_appearance.padding_x,
                terminal_appearance.padding_y + terminal_model_reserved_top,
            ));
        let secondary_ime_anchor = mixed_secondary_host
            .as_ref()
            .and_then(|target| self.terminals.index_for_context(target))
            .and_then(|index| self.terminals.tabs.get(index))
            .and_then(|tab| {
                alera_gpui_desktop::terminal::terminal_ime_anchor_with_top_inset(
                    tab.screen.cursor(),
                    primary_width,
                    secondary_workbench_height,
                    terminal_cell_width_px,
                    terminal_row_height_px,
                    terminal_appearance,
                    secondary_terminal_model_reserved_top,
                )
            })
            .unwrap_or((
                terminal_appearance.padding_x,
                terminal_appearance.padding_y + secondary_terminal_model_reserved_top,
            ));
        // Observe actual scroll viewport masks in the paint pass, rather
        // than inferring pane sizes from the outer window's chrome.
        let previous_viewport_observations =
            self.terminal_viewport_observations.borrow().clone();
        let viewport_observations = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        self.terminal_viewport_observations = viewport_observations.clone();
        let primary_fit_visible = self.settings_section.is_none()
            && !center_is_editor
            && !graph_in_primary
            && compare_in_primary.is_none()
            && branch_range_in_primary.is_none()
            && working_diff_in_primary.is_none()
            && markdown_in_primary.is_none()
            && web_preview_in_primary.is_none()
            && conflict_in_primary.is_none()
            && !show_center_git_conflict;
        let primary_fit_target = current_primary_host
            .as_ref()
            .zip(primary_terminal)
            .filter(|(target, tab)| {
                primary_fit_visible && tab.running && self.terminals.context_target_is_live(target)
            })
            .map(|(target, _)| target.clone());
        let inner_fit_target = self
            .terminal_panes
            .secondary_index(&self.terminals)
            .filter(|_| !mixed_has_secondary && self.detached_host_window.is_none())
            .and_then(|index| {
                self.terminals
                    .tabs
                    .get(index)
                    .filter(|tab| tab.running)
                    .and_then(|_| self.terminals.context_target_at(index))
            })
            .filter(|target| primary_fit_visible && self.terminals.context_target_is_live(target));
        let mixed_fit_target = mixed_secondary_host
            .as_ref()
            .filter(|target| {
                self.settings_section.is_none() && self.terminals.context_target_is_live(target)
            })
            .filter(|target| {
                self.terminals
                    .index_for_context(target)
                    .and_then(|index| self.terminals.tabs.get(index))
                    .is_some_and(|tab| tab.running)
            })
            .cloned();
        let previous_viewport_targets = previous_viewport_observations
            .iter()
            .map(|proposal| proposal.target.clone())
            .collect::<Vec<_>>();
        let current_viewport_targets = [
            primary_fit_target.clone(),
            inner_fit_target.clone(),
            mixed_fit_target.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        if !workbench_idle_timers::same_target_multiset(
            &previous_viewport_targets,
            &current_viewport_targets,
        ) {
            self.terminal_resize_signal.raise();
        }
        let index_loading = self.file_index_loading;
        let reference_count = self.references_matches.len();
        let reference_symbol = self.references_symbol.clone();
        let reference_truncated = self.references_truncated;
        let references_loading = self.references_loading;
        let references_error = self.references_error.clone();
        let reference_status = if references_loading {
            "Scanning saved workspace files for whole-word text matches…".to_owned()
        } else if let Some(error) = references_error {
            error
        } else if reference_symbol.is_none() {
            "Select a symbol in an Editor and choose Find References (Shift+F12).".to_owned()
        } else if reference_count == 0 {
            "No textual occurrences found in saved workspace files.".to_owned()
        } else {
            format!(
                "{reference_count} text match(es){}",
                if reference_truncated {
                    " · partial results"
                } else {
                    ""
                },
            )
        };
        let reference_rows = Arc::clone(&self.references_matches);
        let search_generation = self.workspace_generation;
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
        let git_visible =
            self.right_sidebar_visible && self.right_sidebar_view == RightSidebarView::Git;
        if git_visible {
            self.ensure_git_repositories(cx);
        }
        // A restored graph tab is shown before the Host has confirmed the saved
        // layout, or without a Host at all, and still needs its commits.
        if !self.git_history_open
            && [PaneSlot::Primary, PaneSlot::Secondary]
                .into_iter()
                .any(|pane| {
                    self.mixed_panes.active_in(pane) == Some(&WorkbenchTabIdentity::GitHistory)
                })
        {
            self.git_history_open = true;
            self.refresh_git_history(cx);
        }
        let git_active = self.has_git_repository();
        let sidebar_history = (git_visible && git_active).then(|| {
            self.render_sidebar_history_section((context_width - 16.).max(0.), window, cx)
        });

        div()
            .size_full()
            .key_context("AleraGpuiWorkbench")
            .relative()
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(|this, _, _, cx| {
                if !this.native_context_menu_open {
                    this.native_context_menu_open = true;
                    cx.notify();
                }
            }))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.native_context_menu_open || this.native_popup_menu_open {
                    this.native_context_menu_open = false;
                    this.native_popup_menu_open = false;
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                if this.drag_sidebar_history(event, cx) { return; }
                let Some(drag) = this.sidebar_resize_drag else { return; };
                if event.pressed_button != Some(gpui::MouseButton::Left) {
                    this.sidebar_resize_drag = None;
                    this.save_sidebar_layout(cx);
                    cx.notify();
                    return;
                }
                let delta = f32::from(event.position.x) - drag.start_x;
                let viewport = f32::from(window.viewport_size().width);
                match drag.side {
                    SidebarResizeSide::Projects => {
                        let context = if this.right_sidebar_visible {
                            this.right_sidebar_width
                        } else {
                            PROJECTS_COLLAPSED_WIDTH
                        };
                        this.projects_sidebar_width = clamp_projects_sidebar_width(
                            drag.start_width + delta, viewport - PROJECTS_COLLAPSED_WIDTH, context,
                        );
                    }
                    SidebarResizeSide::Context => {
                        let projects = if this.projects_sidebar_collapsed {
                            PROJECTS_COLLAPSED_WIDTH
                        } else {
                            PROJECTS_COLLAPSED_WIDTH + this.projects_sidebar_width
                        };
                        this.right_sidebar_width = clamp_context_sidebar_width(
                            drag.start_width - delta, viewport, projects,
                        );
                    }
                }
                cx.notify();
            }))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.git_sidebar_history.drag.take().is_some() { cx.notify(); }
                if this.sidebar_resize_drag.take().is_some() {
                    this.save_sidebar_layout(cx);
                    cx.notify();
                }
            }))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.git_sidebar_history.drag.take().is_some() { cx.notify(); }
                if this.sidebar_resize_drag.take().is_some() {
                    this.save_sidebar_layout(cx);
                    cx.notify();
                }
            }))
            .when(cfg!(windows), |root| {
                #[cfg(windows)]
                { root.on_action(cx.listener(Self::show_document_find_action)) }
                #[cfg(not(windows))]
                { root }
            })
            .on_action(cx.listener(Self::reload_document_shortcut))
            .on_action(cx.listener(Self::close_split_shortcut))
            .on_action(cx.listener(|view, _: &SplitWorkbenchRight, window, cx| view.directional_split_shortcut(PaneDirection::Right, window, cx)))
            .on_action(cx.listener(|view, _: &SplitWorkbenchDown, window, cx| view.directional_split_shortcut(PaneDirection::Down, window, cx)))
            .on_action(cx.listener(Self::open_settings_shortcut))
            .on_action(cx.listener(Self::open_command_palette_shortcut))
            .on_action(cx.listener(Self::add_project_shortcut))
            .on_action(cx.listener(Self::create_workspace_shortcut))
            .on_action(cx.listener(Self::open_workspace_external_editor_shortcut))
            .on_action(cx.listener(Self::find_terminal_shortcut))
            .on_action(cx.listener(Self::composer_terminal_shortcut))
            .on_action(cx.listener(Self::toggle_projects_sidebar_shortcut))
            .on_action(cx.listener(Self::toggle_management_shortcut))
            .on_action(cx.listener(|view, _: &NavigateWorkspaceBack, window, cx| view.navigate_workspace_shortcut(false, window, cx)))
            .on_action(cx.listener(|view, _: &NavigateWorkspaceForward, window, cx| view.navigate_workspace_shortcut(true, window, cx)))
            .on_action(cx.listener(|view, _: &NextMixedTab, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Next, window, cx)))
            .on_action(cx.listener(|view, _: &PreviousMixedTab, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Previous, window, cx)))
            .on_action(cx.listener(Self::close_mixed_tab_shortcut))
            .on_action(cx.listener(Self::new_terminal_shortcut))
            .on_action(cx.listener(Self::toggle_dashboard_shortcut))
            .on_action(cx.listener(|view, _: &SelectMixedTab1, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(1), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab2, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(2), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab3, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(3), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab4, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(4), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab5, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(5), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab6, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(6), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab7, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(7), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab8, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(8), window, cx)))
            .on_action(cx.listener(|view, _: &SelectMixedTab9, window, cx| view.select_mixed_tab_shortcut(TabShortcut::Number(9), window, cx)))
            .on_action(cx.listener(Self::toggle_file_search_action))
            .on_action(cx.listener(Self::toggle_content_search_action))
            .on_action(cx.listener(Self::replace_in_files_shortcut))
            .on_action(cx.listener(Self::open_global_agent_history_action))
            .on_action(cx.listener(Self::run_content_search_action))
            .on_action(cx.listener(Self::find_text_references_action))
            .on_action(cx.listener(Self::go_to_definition_action))
            .on_action(cx.listener(Self::go_to_implementation_action))
            .on_action(cx.listener(Self::explorer_copy_action))
            .on_action(cx.listener(Self::explorer_cut_action))
            .on_action(cx.listener(Self::explorer_paste_action))
            .on_action(cx.listener(Self::git_copy_files_action))
            .on_action(cx.listener(Self::git_cut_files_action))
            .on_action(cx.listener(Self::git_paste_files_action))
            .on_action(cx.listener(Self::explorer_select_all_action))
            .on_action(cx.listener(Self::explorer_rename_action))
            .on_action(cx.listener(Self::explorer_delete_action))
            .on_action(cx.listener(Self::explorer_refresh_action))
            .on_action(cx.listener(Self::explorer_up_action))
            .on_action(cx.listener(Self::explorer_down_action))
            .on_action(cx.listener(Self::explorer_first_action))
            .on_action(cx.listener(Self::explorer_last_action))
            .on_action(cx.listener(Self::explorer_open_action))
            .on_action(cx.listener(Self::explorer_preview_action))
            .on_action(cx.listener(Self::explorer_new_file_action))
            .on_action(cx.listener(Self::explorer_new_folder_action))
            .on_action(cx.listener(Self::conflict_next_difference_action))
            .on_action(cx.listener(Self::conflict_previous_difference_action))
            .on_action(cx.listener(Self::conflict_toggle_context_action))
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .font_family("Inter")
            .text_color(rgb(TEXT))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_row_reverse()
                    .child(
                        div()
                            .id("native-right-sidebar-scroll")
                            .w(px(context_width))
                            .min_h_0().min_w_0().overflow_hidden()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .when(!context_expanded, |panel| panel.hidden())
                            .bg(rgb(PANEL))
                            .border_l_1()
                            .border_color(rgb(BORDER))
                            .child(
                                div()
                                    .id("right-sidebar-view-switch")
                                    // Use the same 44px header baseline as Classic.
                                    .h(px(SECTION_HEADER_HEIGHT))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .bg(rgb(PANEL))
                                    .border_b_1()
                                    .border_color(rgb(BORDER))
                                    // Classic uses compact, tooltip-backed icon tabs,
                                    // not a large segmented Explorer/Git text control.
                                    .child(icon_button(
                                        "right-sidebar-explorer", UiIcon::Files, tr(locale, "Explorer"),
                                        self.right_sidebar_view == RightSidebarView::Explorer,
                                    ).on_click(cx.listener(|view, _, _, cx| {
                                        view.right_sidebar_view = RightSidebarView::Explorer;
                                        view.save_sidebar_layout(cx);
                                        cx.notify();
                                    })))
                                    .child(icon_button(
                                        "right-sidebar-search", UiIcon::Search, tr(locale, "Search"),
                                        self.right_sidebar_view == RightSidebarView::Search,
                                    ).on_click(cx.listener(|view, _, window, cx| {
                                        view.open_content_search_panel(window, cx);
                                    })))
                                    .child(icon_button(
                                        "right-sidebar-references", UiIcon::List, tr(locale, "References (textual)"),
                                        self.right_sidebar_view == RightSidebarView::References,
                                    ).on_click(cx.listener(|view, _, _, cx| {
                                        view.open_references_panel(cx);
                                    })))
                                    .child(icon_button(
                                        "right-sidebar-git", UiIcon::Branch, tr(locale, "Source Control"),
                                        self.right_sidebar_view == RightSidebarView::Git,
                                    ).on_click(cx.listener(|view, _, _, cx| {
                                        view.explorer_context_menu = None;
                                        view.right_sidebar_view = RightSidebarView::Git;
                                        view.save_sidebar_layout(cx);
                                        cx.notify();
                                    })))
                                    .child(icon_button(
                                        "right-sidebar-pr", UiIcon::PullRequest, tr(self.settings_menu_locale, "Pull Requests"),
                                        self.right_sidebar_view == RightSidebarView::PullRequests,
                                    ).on_click(cx.listener(|view, _, _, cx| {
                                        view.open_pull_requests_panel(cx);
                                    })))
                                    .child(icon_button(
                                        "right-sidebar-agent-context", UiIcon::Bot, tr(locale, "Agent Context"),
                                        self.right_sidebar_view == RightSidebarView::AgentContext,
                                    ).on_click(cx.listener(|view, _, _, cx| {
                                        view.open_agent_context_panel(cx);
                                    })))
                                    .child(div().flex_1())
                                    .child(icon_button(
                                        "right-sidebar-collapse", UiIcon::ChevronsRight, tr(locale, "Collapse panel"), false,
                                    ).on_click(cx.listener(|this, _, _, cx| {
                                        this.right_sidebar_visible = false;
                                        this.save_sidebar_layout(cx);
                                        cx.notify();
                                    }))),
                            )
                            .when(self.right_sidebar_view == RightSidebarView::AgentContext, |sidebar| sidebar.child(
                                div()
                                    .id("right-agent-context-panel")
                                    .flex_1()
                                    .min_h_0().min_w_0().overflow_hidden()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_h_0()
                                            .flex()
                                            .flex_col()
                                            // This sidebar is for the selected Agent's
                                            // context only. The global Kanban Dashboard
                                            // is always rendered in the central workspace.
                                            .child(native_agent_context_ui::panel(agent_context_overview.as_ref(), &self.agent_context_expanded, self.agent_context_selection.as_ref(), &self.agent_context_pending, self.agent_context_feedback.as_deref(), cx)),
                                    ),
                            ))
                            .when(self.right_sidebar_view == RightSidebarView::Explorer, |sidebar| sidebar.child(
                                div()
                                    .id("right-explorer-panel")
                                    .flex_1()
                                    .min_h_0()
                                    .track_focus(&self.explorer_keyboard_focus)
                                    // Search input must never inherit Explorer's
                                    // Enter, Delete, or Ctrl+A file actions.
                                    .key_context("AleraGpuiExplorer")
                                    .min_w_0().overflow_hidden()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        if this.explorer_context_menu.take().is_some() { cx.notify(); }
                                    }))
                            .child(
                                div()
                                    .id("right-explorer-header")
                                    .h(px(SECTION_HEADER_HEIGHT))
                                    .flex_shrink_0()
                                    .px_2()
                                    .flex()
                                    .justify_between()
                                    .items_center()
                                    .child(div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(workspace_root.file_name()
                                            .map(|name| name.to_string_lossy().to_string())
                                            .unwrap_or_else(|| tr(locale, "Explorer"))))
                                    .child(
                                        div()
                                            .flex()
                                            .gap_1()
                                            .child(
                                                sidebar_icon_button(("explorer-file-action", 0usize), UiIcon::NewFile, tr(self.settings_menu_locale, "New file"), false)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.begin_explorer_action_at_root(ExplorerAction::NewFile, window, cx);
                                                    })),
                                            )
                                            .child(
                                                sidebar_icon_button(("explorer-file-action", 1usize), UiIcon::NewFolder, tr(self.settings_menu_locale, "New folder"), false)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.begin_explorer_action_at_root(ExplorerAction::NewFolder, window, cx);
                                                    })),
                                            )
                                            // Default 315px width: expose Classic's seven icon
                                            // controls in the same order, with the same actions.
                                            // Narrower panels retain all functions in More.
                                            .when(context_width >= 315.0, |toolbar| toolbar
                                                .child(sidebar_icon_button("explorer-save-all", UiIcon::Save,
                                                    tr(self.settings_menu_locale, "Save all files"), false)
                                                    .on_click(cx.listener(|this, _, _, cx| this.save_all_editors(cx))))
                                                .child(sidebar_icon_button("explorer-toggle-ignored",
                                                    if self.explorer_visibility.show_ignored { UiIcon::Visible } else { UiIcon::Hidden },
                                                    tr(self.settings_menu_locale, if self.explorer_visibility.show_ignored { "Hide ignored files" } else { "Show ignored files" }),
                                                    self.explorer_visibility.show_ignored)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let mut next = this.explorer_visibility;
                                                        next.show_ignored = !next.show_ignored;
                                                        this.update_explorer_visibility(next, cx);
                                                    })))
                                                .when(cfg!(windows), |toolbar| toolbar.child(
                                                    sidebar_icon_button("explorer-toggle-hidden",
                                                        if self.explorer_visibility.show_hidden { UiIcon::Visible } else { UiIcon::Hidden },
                                                        tr(self.settings_menu_locale, if self.explorer_visibility.show_hidden { "Hide hidden items" } else { "Show hidden items" }),
                                                        self.explorer_visibility.show_hidden)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let mut next = this.explorer_visibility;
                                                            next.show_hidden = !next.show_hidden;
                                                            this.update_explorer_visibility(next, cx);
                                                        }))
                                                ))
                                                .child(sidebar_icon_button("explorer-collapse-all", UiIcon::CollapseAll,
                                                    tr(self.settings_menu_locale, "Collapse All"), false)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(tree) = &mut this.tree {
                                                            if let Err(error) = tree.collapse_all() {
                                                                this.model.set_error_status(tr(this.settings_menu_locale, "Collapse All failed: {error}").replace("{error}", &error.to_string()));
                                                            }
                                                        }
                                                        this.tree_mode = true;
                                                        cx.notify();
                                                    })))
                                            )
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
                                                            PopupMenuItem::new(tr(locale, if ignored {
                                                                "Hide ignored files"
                                                            } else {
                                                                "Show ignored files"
                                                            }))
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
                                                                PopupMenuItem::new(tr(locale, if hidden {
                                                                    "Hide hidden items"
                                                                } else {
                                                                    "Show hidden items"
                                                                }))
                                                                .on_click(move |_, _, cx| {
                                                                    let _ = hidden_owner.update(cx, |view, cx| {
                                                                        let mut next = view.explorer_visibility;
                                                                        next.show_hidden = !next.show_hidden;
                                                                        view.update_explorer_visibility(next, cx);
                                                                    });
                                                                }),
                                                            );
                                                        }
                                                        let save_owner = owner.clone();
                                                        menu = menu.item(PopupMenuItem::new(tr(locale, "Save all files"))
                                                            .on_click(move |_, _, cx| {
                                                                let _ = save_owner.update(cx, |view, cx| view.save_all_editors(cx));
                                                            }));
                                                        let collapse_owner = owner.clone();
                                                        menu.item(PopupMenuItem::new(tr(locale, "Collapse All"))
                                                            .on_click(move |_, _, cx| {
                                                                let _ = collapse_owner.update(cx, |view, cx| {
                                                                    if let Some(tree) = &mut view.tree {
                                                                        if let Err(error) = tree.collapse_all() {
                                                                            view.model.set_error_status(tr(view.settings_menu_locale, "Collapse All failed: {error}").replace("{error}", &error.to_string()));
                                                                        }
                                                                    }
                                                                    view.tree_mode = true;
                                                                    cx.notify();
                                                                });
                                                            }))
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
                                                sidebar_icon_button("explorer-refresh", UiIcon::Refresh, tr(self.settings_menu_locale, "Refresh"), false)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.model.refresh_directory();
                                                        if let Some(tree) = &mut this.tree {
                                                            if let Err(error) = tree.refresh() {
                                                                this.model.set_error_status(tr(this.settings_menu_locale, "Tree refresh failed: {error}").replace("{error}", &error.to_string()));
                                                            }
                                                        }
                                                        this.refresh_git(cx);
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                self.render_explorer_filter(explorer_filter_active, cx),
                            )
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
                                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        if this.explorer_context_menu.take().is_some() { cx.notify(); }
                                    }))
                                    .when(explorer_filter_active && explorer_filter_empty,
                                        |view| view.child(div().px_3().py_3().text_xs()
                                            .text_color(rgb(MUTED))
                                            .child(tr(self.settings_menu_locale, if index_loading { "Indexing workspace files…" } else { "No matching files or folders" }))))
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
                                        view.child(div().text_color(rgb(MUTED)).child(tr(self.settings_menu_locale, "Showing the first {count} items").replace("{count}", &alera_gpui_desktop::workspace_tree::MAX_TREE_ROWS.to_string())))
                                    })
                                    .context_menu(Self::kit_explorer_context_menu(
                                        cx.entity().downgrade(),
                                        None,
                                    )),
                            )
                            ))
                            .when(self.right_sidebar_view == RightSidebarView::Search, |sidebar| sidebar.child(
                                self.render_content_search_panel(search_generation, cx),
                            ))
                            .when(self.right_sidebar_view == RightSidebarView::References && self.semantic_navigation.visible(), |sidebar| sidebar.child(self.render_semantic_navigation(cx)))
                            .when(self.right_sidebar_view == RightSidebarView::References && !self.semantic_navigation.visible(), |sidebar| sidebar.child(
                                div()
                                    .id("right-references-panel")
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .min_w_0().overflow_hidden()
                                    .child(
                                        div()
                                            .h(px(SECTION_HEADER_HEIGHT))
                                            .px_2()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .border_b_1()
                                            .border_color(rgb(BORDER))
                                            .child(div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(match &reference_symbol {
                                                    Some(symbol) => tr_message(locale, &format!("TEXT REFERENCES · {symbol}")),
                                                    None => tr(locale, "TEXT REFERENCES").into(),
                                                }))
                                            .child(icon_button(
                                                "references-run", UiIcon::Search,
                                                tr(locale, "Find References at Editor cursor (Shift+F12)"), references_loading,
                                            ).on_click(cx.listener(|this, _, window, cx| {
                                                this.run_language_navigation(alera_gpui_desktop::native_language_server::NavigationKind::References, window, cx);
                                            })))
                                            .child(icon_button(
                                                "references-clear", UiIcon::Close, tr(locale, "Clear References"), false,
                                            ).on_click(cx.listener(|this, _, _, cx| {
                                                this.clear_text_references(cx);
                                            }))),
                                    )
                                    .child(div().px_3().py_2().text_xs().text_color(rgb(MUTED))
                                        .child(tr(locale, "Textual word matches, not language-server references. Saved files only.")))
                                    .child(div().px_3().py_2().text_xs().text_color(rgb(MUTED))
                                        .child(tr_message(locale, &reference_status)))
                                    .child(
                                        {
                                            use alera_gpui_desktop::worktree_content_search::{
                                                reference_starts_file, REFERENCE_RESULT_ROW_HEIGHT, REFERENCE_HEADER_HEIGHT,
                                            };
                                            let sizes = std::rc::Rc::new((0..reference_rows.len()).map(|i| {
                                                gpui::size(px(0.), px(REFERENCE_RESULT_ROW_HEIGHT + if reference_starts_file(&reference_rows, i) {
                                                    REFERENCE_HEADER_HEIGHT
                                                } else { 0. }))
                                            }).collect::<Vec<_>>());
                                            gpui_kit::base::v_virtual_list(
                                                cx.entity(), "reference-results-scroll", sizes,
                                                move |_, range, _, cx| {
                                                    range.map(|i| {
                                                        let hit = reference_rows[i].clone();
                                                        let file_header = reference_starts_file(&reference_rows, i);
                                                        let snapshot = Arc::clone(&reference_rows);
                                                let path = hit.hit.path.clone();
                                                let file_name = path.file_name()
                                                    .map(|value| value.to_string_lossy().to_string())
                                                    .unwrap_or_else(|| path.display().to_string());
                                                let path_hint = path.display().to_string();
                                                let snippet = hit.hit.snippet.clone();
                                                let position = format!("{}:{}", hit.hit.line, hit.hit.column);
                                                div()
                                                    .id(("reference-row", i))
                                                    .w_full().min_w_0().flex().flex_col()
                                                    .h(px(REFERENCE_RESULT_ROW_HEIGHT + if file_header { REFERENCE_HEADER_HEIGHT } else { 0. }))
                                                    .when(file_header, |row| row.child(
                                                        div()
                                                            .id(("reference-file-header", i))
                                                            .h(px(REFERENCE_HEADER_HEIGHT)).px_2().py_0()
                                                            .bg(rgb(PANEL))
                                                            .border_b_1()
                                                            .border_color(rgb(BORDER))
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(explorer_file_icon_element(&file_name, false, false, 15.0, MUTED))
                                                            .child(div().min_w_0().flex_1().truncate().text_sm()
                                                                .font_weight(gpui::FontWeight::SEMIBOLD).child(file_name))
                                                            .tooltip(move |window, cx| {
                                                                gpui_kit::component::tooltip::Tooltip::new(path_hint.clone())
                                                                    .build(window, cx)
                                                            })
                                                    ))
                                                    .child({
                                                        let row_item = gpui_kit::component::list::ListItem::new(("reference-match", i))
                                                            .w_full().min_w_0().h(px(REFERENCE_RESULT_ROW_HEIGHT)).px_3().py_1()
                                                            .accessibility_label(format!("{} · {}", path.display(), position))
                                                            .child(div().w_full().min_w_0().flex().flex_col().gap_1()
                                                                .child(div().text_xs().text_color(rgb(MUTED)).child(position))
                                                                .child(div().min_w_0().truncate().text_xs().child(snippet)))
                                                            .on_click(cx.listener({
                                                                let hit = hit.clone();
                                                                let snapshot = Arc::clone(&snapshot);
                                                                move |this, event: &gpui::ClickEvent, window, cx| {
                                                                    if this.workspace_generation == search_generation
                                                                        && Arc::ptr_eq(&this.references_matches, &snapshot)
                                                                    {
                                                                        this.open_reference_hit_with_mode(
                                                                            &hit,
                                                                            Self::is_open_beside_modifier(&event.modifiers()),
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    }
                                                                }
                                                            }));
                                                        let menu_owner = cx.entity().downgrade();
                                                        let menu_snapshot = Arc::clone(&snapshot);
                                                        div()
                                                            .id(("reference-match-menu", i))
                                                            .w_full()
                                                            .child(row_item)
                                                            .context_menu(move |menu, _, cx| {
                                                                let locale = menu_owner
                                                                    .upgrade()
                                                                    .map(|entity| entity.read(cx).settings_menu_locale)
                                                                    .unwrap_or_else(|| UiLocale::from_preference("system"));
                                                                let owner = menu_owner.clone();
                                                                let hit = hit.clone();
                                                                let snapshot = Arc::clone(&menu_snapshot);
                                                                menu.item(
                                                                    gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                                        locale,
                                                                        "Open in Other Pane",
                                                                    ))
                                                                    .on_click(move |_, window, cx| {
                                                                        let _ = owner.update(cx, |this, cx| {
                                                                            if this.workspace_generation == search_generation
                                                                                && Arc::ptr_eq(&this.references_matches, &snapshot)
                                                                            {
                                                                                this.open_reference_hit_with_mode(&hit, true, window, cx);
                                                                            }
                                                                        });
                                                                    }),
                                                                )
                                                            })
                                                    })
                                                    }).collect::<Vec<_>>()
                                                },
                                            ).track_scroll(&self.references_results_scroll).flex_1().min_h_0().w_full()
                                        },
                                    ),
                            ))
                            .when(self.right_sidebar_view == RightSidebarView::PullRequests, |sidebar| sidebar.child(
                                self.render_pull_request_panel(cx),
                            ))
                            .when(self.right_sidebar_view == RightSidebarView::Git, |sidebar| sidebar.child(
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
                                    .min_h_0().min_w_0().overflow_hidden()
                                    .flex()
                                    .flex_col()
                                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                                        window.focus(&this.git_keyboard_focus, cx);
                                    }))
                                    .on_drop(cx.listener(move |this, drag: &ExplorerDragBatch, _, cx| {
                                        cx.stop_propagation();
                                        if this.workspace_generation != git_drag_generation { return; }
                                        let root = this.git_root().to_path_buf();
                                        this.drop_explorer_batch(drag, &root, cx);
                                    }))
                                    .on_drop(cx.listener(move |this, paths: &gpui::ExternalPaths, _, cx| {
                                        cx.stop_propagation();
                                        if this.workspace_generation != git_drag_generation { return; }
                                        this.import_explorer_drop(paths.paths().to_vec(), None, cx);
                                    }))
                                    .when(git_sidebar_matches == 0, |list| list.child(
                                        div().px_2().py_3().text_xs().text_color(rgb(MUTED))
                                            .child(tr(self.settings_menu_locale, if git_sidebar_total == 0 {
                                                "No changes"
                                            } else {
                                                "No files match the current filter"
                                            }))
                                    ))
                                    .child(self.render_git_changes_list(git_changes_list, cx)),
                            )
                                    )
                            // A requested comparison has its own section above history.
                            .when(git_branch_compare_loading || git_branch_compare.is_some(), |sidebar| {
                                sidebar.child(div().id("git-sidebar-explicit-comparison").flex().flex_col().max_h(px(180.)).overflow_y_scroll()
                                    .when(git_branch_compare_loading, |panel| panel.child(
                                        div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Comparing branch files…"))
                                    ))
                                    .when_some(git_branch_compare, |panel, comparison| {
                                        let target = comparison.selected_branch.clone();
                                        let reverse = comparison.direction == CompareDirection::SelectedToCurrent;
                                        let generation = self.workspace_generation;
                                        let reverse_snapshot = comparison.clone();
                                        let list = self.render_compared_file_list(
                                            comparison.clone(), false, cx,
                                        );
                                        panel.child(div()
                                            .flex().flex_col().gap_1()
                                            .child(div().flex().items_center().gap_2()
                                                .child(div().flex_1().min_w_0().text_xs()
                                                    .text_color(rgb(TEXT)).child(comparison.title()))
                                                .child(icon_button("git-compare-flip", UiIcon::History,
                                                    tr(locale, "Reverse comparison direction (merge-base to other branch)"), false)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if !this.comparison_snapshot_is_current(generation, &reverse_snapshot, false) { return; }
                                                        let next = if reverse {
                                                            CompareDirection::CurrentToSelected
                                                        } else {
                                                            CompareDirection::SelectedToCurrent
                                                        };
                                                        this.compare_git_branch_files(target.clone(), next, cx);
                                                    }))))
                                            .child(div().id("git-compare-files")
                                                .h(px((comparison.files.len() as f32 * native_compared_file_ui::COMPARED_FILE_ROW_HEIGHT).min(150.)))
                                                .min_h_0().flex_shrink_0().w_full().child(list)))
                                    })
                                )
                            })
                            // Classic docks Git History after the changed-file list.
                            .children(sidebar_history)
                            ))
                    )
                    .child(
                        div()
                            .id("right-sidebar-rail")
                            .w(px(PROJECTS_COLLAPSED_WIDTH))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .when(context_expanded, |rail| rail.hidden())
                            .items_center()
                            .bg(rgb(PANEL))
                            .border_l_1()
                            .border_color(rgb(BORDER))
                            .child(div().h(px(8.0)))
                            .child(icon_button("right-rail-explorer", UiIcon::Files, tr(locale, "Explorer"), false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.right_sidebar_view = RightSidebarView::Explorer;
                                    this.right_sidebar_visible = true;
                                    this.save_sidebar_layout(cx);
                                    cx.notify();
                                })))
                            .child(icon_button("right-rail-search", UiIcon::Search, tr(locale, "Search"), false)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_content_search_panel(window, cx);
                                })))
                            .child(icon_button("right-rail-references", UiIcon::List, tr(locale, "References"), false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_references_panel(cx);
                                })))
                            .child(icon_button("right-rail-git", UiIcon::Branch, tr(locale, "Source Control"), false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.right_sidebar_view = RightSidebarView::Git;
                                    this.explorer_context_menu = None;
                                    this.right_sidebar_visible = true;
                                    this.save_sidebar_layout(cx);
                                    cx.notify();
                                })))
                            .child(icon_button("right-rail-pr", UiIcon::PullRequest, tr(self.settings_menu_locale, "Pull Requests"), false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_pull_requests_panel(cx);
                                })))
                            .child(icon_button("right-rail-agents", UiIcon::Bot, tr(locale, "Agent Context"), self.right_sidebar_view == RightSidebarView::AgentContext)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_agent_context_panel(cx);
                                })))
                            .child(div().flex_1())
                            .child(icon_button("right-rail-expand", UiIcon::ChevronsLeft, tr(locale, "Expand panel"), false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.right_sidebar_visible = true;
                                    this.save_sidebar_layout(cx);
                                    cx.notify();
                                }))),
                    )
                    .child(
                        div()
                            .id("right-sidebar-resize-handle")
                            .relative()
                            .when(!context_expanded, |handle| handle.hidden())
                            .w(px(SIDEBAR_RESIZE_HANDLE_WIDTH))
                            .flex_shrink_0()
                            .h_full()
                            .when(context_expanded, |divider| divider.child(
                                // Kit owns the hit band, cursor and hover/pressed visuals.
                                // Keep Workbench's clamped width and Host persistence.
                                resize_handle::<(), Workbench>("right-sidebar-kit-resize-band", gpui::Axis::Horizontal)
                                    .inside(HandleEdge::Leading)
                                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                        this.sidebar_resize_drag = Some(SidebarResizeDrag {
                                            side: SidebarResizeSide::Context,
                                            start_x: f32::from(event.position.x),
                                            start_width: this.right_sidebar_width,
                                        });
                                        cx.stop_propagation();
                                        cx.notify();
                                    })),
                            )),
                    )
                    .child(div()
                        .id("native-center")
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(
                        // Central page routing: only one child owns the center
                        // height. No absolute modal and no hidden flex sibling.
                        if self.global_agent_maximized {
                            div()
                                .id("global-agent-center-page")
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .bg(rgb(BG))
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .id("global-agent-center-tab-bar")
                                        .h(px(TAB_STRIP_HEIGHT))
                                        .pr_3()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .bg(rgb(TOOLBAR))
                                        .border_b_1()
                                        .border_color(rgb(BORDER))
                                        .children(self.chat_tabs(cx))
                                        .child(icon(UiIcon::List, 14.0, TEXT))
                                        .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale, "Dashboard")))
                                        .child(div().flex_1())
                                        .child(
                                            native_components::compact_action(
                                                "global-agent-return-workspace", tr(locale, "← Workspace"), true,
                                            )
                                                .on_click(cx.listener(|view, _, _, cx| {
                                                    view.return_from_agent_dashboard(cx);
                                                })),
                                        ),
                                )
                                .child(native_global_agents_ui::panel(self, cx))
                                .into_any_element()
                        } else {
                        let cover = self.workspace_cover();
                        let covered = cover.is_some();
                        // The chat tab stands in the pane at the upper left, in
                        // its uppermost row.
                        let chat_in_second = mixed_has_secondary && mixed_secondary_first;
                        let second_two_rows = if mixed_split_horizontal { shared_pinned_row } else { secondary_two_rows };
                        // Stacked panes carry their own tab chrome, so reverse
                        // visual order moves the header together with its content.
                        let primary_chrome = div()
                            .flex()
                            .flex_col()
                            .flex_shrink_0()
                            .child(
                                div()
                                    .id("mixed-pane-aligned-headers")
                                    .flex()
                                    .when(mixed_split_horizontal && mixed_secondary_first, |header| header.flex_row_reverse())
                                    .min_w_0()
                                    .child(
                                        div()
                                            .id("mixed-primary-header-column")
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                            .child(
                                div()
                                    .id("mixed-primary-pinned-tab-strip")
                                    .map(|strip| Self::strip_takes_dropped_files(strip, PaneSlot::Primary, cx))
                                    .when(shared_pinned_row, |row| {
                                        row.h(px(TAB_STRIP_HEIGHT))
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .bg(rgb(TOOLBAR))
                                            .border_b_1()
                                            .border_color(rgb(BORDER))
                                            .children((!chat_in_second).then(|| self.chat_tabs(cx)).flatten())
                                            .child(div()
                                                .id("mixed-primary-pinned-tabs-scroll")
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .overflow_x_scroll()
                                                .pl(px(TAB_STRIP_LEADING_PADDING))
                                                .children((if primary_two_rows { primary_pinned_tabs } else { Vec::new() }).into_iter().enumerate().map(|(index, tab)| {
                                                let selected = !covered && mixed_primary_active.as_ref() == Some(&tab.identity);
                                                let preview = self.is_preview_tab(&tab.identity);
                                                Self::render_mixed_tab_chip(
                                                    index + 512,
                                                    tab,
                                                    PaneSlot::Primary,
                                                    selected,
                                                    true, preview,
                                                    mixed_drag_generation,
                                                    &self.terminals.sessions,
                                                    &self.host_pin_snapshots,
                                                    !self.terminals.session_list_is_stale(),
                                                    show_agent_task_summaries, self.settings_menu_locale, &open_place,
                                                    cx,
                                                )
                                            })))
                                    }),
                            )
                            .child(
                                div()
                                    .id("mixed-workbench-tab-strip")
                                    .map(|strip| Self::strip_takes_dropped_files(strip, PaneSlot::Primary, cx))
                                    // Flutter Classic uses ONE 44px mixed content
                                    // strip. Terminal/Editor are tab kinds, not
                                    // top-level navigation modes.
                                    .h(px(TAB_STRIP_HEIGHT))
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .bg(rgb(TOOLBAR))
                                    .border_b_1()
                                    .border_color(rgb(BORDER))
                                    .children((!chat_in_second && !shared_pinned_row).then(|| self.chat_tabs(cx)).flatten())
                                    .child(
                                        div()
                                            .id("mixed-tabs-scroll")
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .overflow_x_scroll()
                                            .pl(px(TAB_STRIP_LEADING_PADDING))
                                            .track_scroll(&self.tab_strips[0].0)
                                            .children(mixed_primary_tabs.into_iter().enumerate().map(|(index, tab)| {
                                                let selected = !covered && !showing_explorer_preview
                                                    && mixed_primary_active.as_ref() == Some(&tab.identity);
                                                let pinned = pinned_ids.contains(&tab.identity);
                                                let preview = self.is_preview_tab(&tab.identity);
                                                Self::render_mixed_tab_chip(
                                                    index, tab, PaneSlot::Primary, selected, pinned, preview,
                                                    mixed_drag_generation, &self.terminals.sessions, &self.host_pin_snapshots, !self.terminals.session_list_is_stale(), show_agent_task_summaries, self.settings_menu_locale, &open_place, cx,
                                                )
                                            }))
                                            .children(git_original_tabs.into_iter().enumerate().map(|(index, tab)| {
                                                let id = tab.instance;
                                                let active = !covered && active_git_original.as_ref().is_some_and(|selected| selected.instance == id);
                                                let title = tab.title();
                                                native_components::tab_chip_shell(("git-original-tab", index), active)
                                                    .child(div()
                                                        .id(("git-original-tab-select", index))
                                                        .min_w_0().max_w(px(210.0)).flex()
                                                        .items_center().gap_1()
                                                        .cursor_pointer().text_sm()
                                                        .text_color(rgb(if active { TEXT } else { MUTED }))
                                                        .child(icon(UiIcon::File, 12.0, MUTED))
                                                        .child(div().truncate().child(title))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.focus_git_original_tab(id, cx);
                                                        })))
                                                    .child(tab_close_button(("git-original-tab-close", index),
                                                        tr(self.settings_menu_locale, "Close immutable Git original"))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.close_git_original_tab(id, cx);
                                                        })))
                                            }))
                                            // Legacy Explorer preview tabs belong
                                            // to the same visual strip, never a
                                            // second line beneath live tabs.
                                            .children(tabs.into_iter().map(|(index, title, ticket, transient)| {
                                                let selected = !covered && showing_explorer_preview && active_tab == Some(index);
                                                let file_icon = explorer_file_icon_element(&title, false, false, 12.0, if selected { TEXT } else { MUTED });
                                                native_components::tab_chip_shell(("file-preview-tab", index), selected)
                                                    .child({
                                                        let chip = div()
                                                            .id(("file-tab", index))
                                                            .min_w_0()
                                                            .max_w(px(180.0))
                                                            .flex()
                                                            .items_center()
                                                            .gap_1()
                                                            .cursor_pointer()
                                                            .text_color(rgb(if selected { TEXT } else { MUTED }))
                                                            .child(file_icon)
                                                            .child(
                                                                div()
                                                                    .min_w_0()
                                                                    .max_w(px(160.0))
                                                                    .truncate()
                                                                    .text_sm()
                                                                    .when(transient, |label| label.italic())
                                                                    .child(title),
                                                            )
                                                            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                                                                this.model.activate_tab(index);
                                                                this.release_primary_center_overlays(PaneSlot::Primary);
                                                                if event.click_count() >= 2 && transient {
                                                                    if let Some(path) = this.model.selected_path().map(PathBuf::from) {
                                                                        this.open_explorer_file_in_alera(&path, window, cx);
                                                                    }
                                                                } else {
                                                                    this.mixed_panes.focus_pane(PaneSlot::Primary);
                                                                    this.explorer_preview_active = true;
                                                                    this.clear_dashboard_popup_state();
                                                                    this.global_agent_maximized = false;
                                                                    this.global_agent_history_open = false;
                                                                    this.center_view = CenterView::Editor;
                                                                    window.focus(&this.explorer_keyboard_focus, cx);
                                                                }
                                                                this.persist_preview_selection_change(false, cx);
                                                                cx.notify();
                                                            }));
                                                        chip.context_menu(Self::kit_legacy_preview_menu(
                                                            cx.entity().downgrade(),
                                                            self.workspace_generation,
                                                            ticket,
                                                        ))
                                                    })
                                                    .child(
                                                        tab_close_button(("file-tab-close", index), tr(self.settings_menu_locale, "Close preview"))
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.close_legacy_preview_tab(index, cx);
                                                            })),
                                                    )
                                            }))
                                            .children((!self.tab_strip_overflows(PaneSlot::Primary)).then(|| self.render_primary_new_tab(terminal_creating, cx)))
                                            .when(self.detached_editor_window.is_some(), |strip| {
                                                strip.child(native_components::action_button(
                                                    "return-detached-editor",
                                                    tr(self.settings_menu_locale, "Return Editor"),
                                                    false, false,
                                                ).on_click(cx.listener(|view, _, window, cx| {
                                                    view.request_return_detached_editor(window, cx);
                                                })))
                                            })
                                            .child(
                                                div()
                                                    .id("mixed-tabs-empty-area")
                                                    .flex_1()
                                                    .min_w(px(40.0))
                                                    .h(px(TAB_STRIP_HEIGHT - 1.0))
                                                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                                                        if event.click_count() == 2 {
                                                            this.new_editor_in_pane(PaneSlot::Primary, cx);
                                                        }
                                                    }))
                                                    .on_drop(cx.listener(|this, drag: &MixedTabDrag, window, cx| {
                                                        this.drop_mixed_tab_on_strip_tail(drag, PaneSlot::Primary, window, cx);
                                                    })),
                                            ),
                                    )
                                    .child(self.render_tab_strip_chevrons(PaneSlot::Primary, cx))
                                    .children(self.tab_strip_overflows(PaneSlot::Primary).then(|| self.render_primary_new_tab(terminal_creating, cx)))
                                    .child(
                                        icon_button("mixed-pane-actions", UiIcon::More, tr(self.settings_menu_locale, "Pane actions"), false)
                                            .dropdown_menu(Self::kit_pane_actions_menu(
                                                cx.entity().downgrade(),
                                                mixed_primary_active.clone(),
                                                mixed_has_secondary,
                                            ))
                                            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                                                view.native_popup_menu_open = *open;
                                                cx.notify();
                                            })),
                                    ),
                            )
                                    )
                                    .child(if mixed_has_secondary && mixed_split_horizontal {
                                        div()
                                            .id("mixed-secondary-header-column")
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .when(!mixed_secondary_first, |header| header.border_l_1())
                                            .when(mixed_secondary_first, |header| header.border_r_1())
                                            .border_color(rgb(BORDER))
                                            .child(
                                                div()
                                                    .id("mixed-secondary-pinned-tab-strip")
                                                    .map(|strip| Self::strip_takes_dropped_files(strip, PaneSlot::Secondary, cx))
                                                    .when(shared_pinned_row, |row| {
                                                        row.h(px(TAB_STRIP_HEIGHT))
                                                            .min_w_0()
                                                            .flex()
                                                            .items_center()
                                                            .bg(rgb(TOOLBAR))
                                                            .border_b_1()
                                                            .border_color(rgb(BORDER))
                                                            .children(chat_in_second.then(|| self.chat_tabs(cx)).flatten())
                                                            .child(div()
                                                                .id("mixed-secondary-pinned-tabs-scroll")
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .items_center()
                                                                .overflow_x_scroll()
                                                                .pl(px(TAB_STRIP_LEADING_PADDING))
                                                                .children((if secondary_two_rows { secondary_pinned_tabs.clone() } else { Vec::new() }).into_iter().enumerate().map(|(index, tab)| {
                                                                let selected = !covered && mixed_secondary_active.as_ref() == Some(&tab.identity);
                                                                let preview = self.is_preview_tab(&tab.identity);
                                                                Self::render_mixed_tab_chip(
                                                                    index + 512,
                                                                    tab,
                                                                    PaneSlot::Secondary,
                                                                    selected,
                                                                    true, preview,
                                                                    mixed_drag_generation,
                                                                    &self.terminals.sessions,
                                                                    &self.host_pin_snapshots,
                                                                    !self.terminals.session_list_is_stale(),
                                                                    show_agent_task_summaries, self.settings_menu_locale, &open_place,
                                                                    cx,
                                                                )
                                                            })))
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .id("mixed-secondary-toolbar")
                                                    .map(|strip| Self::strip_takes_dropped_files(strip, PaneSlot::Secondary, cx))
                                                    .h(px(TAB_STRIP_HEIGHT))
                                                    .pr_2()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .bg(rgb(TOOLBAR))
                                                    .border_b_1()
                                                    .border_color(rgb(BORDER))
                                                    .children((chat_in_second && !second_two_rows).then(|| self.chat_tabs(cx)).flatten())
                                                    .child(
                                                        div()
                                                            .id("mixed-secondary-tabs-scroll")
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .items_center()
                                                            .overflow_x_scroll()
                                                            .pl(px(TAB_STRIP_LEADING_PADDING))
                                                            .track_scroll(&self.tab_strips[1].0)
                                                            .children(mixed_secondary_tabs.clone().into_iter().enumerate().map(|(index, tab)| {
                                                                let selected = !covered && mixed_secondary_active.as_ref() == Some(&tab.identity);
                                                                let pinned = pinned_ids.contains(&tab.identity);
                                                                let preview = self.is_preview_tab(&tab.identity);
                                                                Self::render_mixed_tab_chip(
                                                                    index, tab, PaneSlot::Secondary, selected, pinned, preview,
                                                                    mixed_drag_generation, &self.terminals.sessions, &self.host_pin_snapshots, !self.terminals.session_list_is_stale(), show_agent_task_summaries, self.settings_menu_locale, &open_place, cx,
                                                                )
                                                            }))
                                                            .child(
                                                                div()
                                                                    .id("mixed-secondary-tabs-empty-area")
                                                                    .flex_1()
                                                                    .min_w(px(40.0))
                                                                    .h(px(TAB_STRIP_HEIGHT - 1.0))
                                                                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                                                                        if event.click_count() == 2 {
                                                                            this.new_editor_in_pane(PaneSlot::Secondary, cx);
                                                                        }
                                                                    }))
                                                                    .on_drop(cx.listener(|this, drag: &MixedTabDrag, window, cx| {
                                                                        this.drop_mixed_tab_on_strip_tail(drag, PaneSlot::Secondary, window, cx);
                                                                    })),
                                                            )

                                                    )
                                                    .child(self.render_tab_strip_chevrons(PaneSlot::Secondary, cx))
                                                    .child({
                                                        let owner = cx.entity().downgrade();
                                                        let refresh_owner = owner.clone();
                                                        let target = PaneAttachGuard::capture(
                                                            self.workspace_generation,
                                                            PaneSlot::Secondary,
                                                            &self.mixed_panes,
                                                        );
                                                        let installed = self.installed_agent_clis.clone();
                                                        icon_button("mixed-secondary-new-tab", UiIcon::Add, tr(self.settings_menu_locale, "New Tab in second pane"), terminal_creating
                                                            && self.terminal_create_pane.as_ref().is_some_and(|pending| pending.target.pane() == PaneSlot::Secondary))
                                                            .w(px(28.0))
                                                            .h(px(28.0))
                                                            .dropdown_menu(Self::kit_new_tab_menu(
                                                                owner,
                                                                target,
                                                                installed,
                                                            ))
                                                            .on_open_change(move |open, _, cx| {
                                                                let _ = refresh_owner.update(cx, |view, cx| {
                                                                    view.native_popup_menu_open = *open;
                                                                    if *open {
                                                                        view.refresh_installed_agent_clis(cx);
                                                                    }
                                                                    cx.notify();
                                                                });
                                                            })
                                                    })
                                                    .child(
                                                        icon_button("mixed-secondary-pane-actions", UiIcon::More, tr(self.settings_menu_locale, "Second pane actions"), false)
                                                            .dropdown_menu(Self::kit_pane_actions_menu(
                                                                cx.entity().downgrade(),
                                                                mixed_secondary_active.clone(),
                                                                mixed_has_secondary,
                                                            ))
                                                            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                                                                view.native_popup_menu_open = *open;
                                                                cx.notify();
                                                            })),
                                                    ),
                                            )
                                            .into_any_element()
                                    } else {
                                        div().h(px(0.0)).into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .h(px(EDITOR_TOOLBAR_HEIGHT))
                                    .px_4()
                                    .bg(rgb(BG))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_sm()
                                    .text_color(rgb(MUTED))
                                    .when(covered || graph_in_primary || compare_in_primary.is_some() || branch_range_in_primary.is_some() || working_diff_in_primary.is_some() || markdown_in_primary.is_some() || conflict_in_primary.is_some() || !show_editor_toolbar || show_center_git_conflict, |panel| panel.hidden())
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(format!("{} · {}", filename, tr(self.settings_menu_locale, "read-only preview"))),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                icon_button("native-editor-new", UiIcon::NewFile, tr(self.settings_menu_locale, "Create new untitled editor"), false)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.new_editor(cx);
                                                    })),
                                            )
                                            .child(
                                                icon_button("native-editor-edit", UiIcon::Edit, tr(self.settings_menu_locale, "Edit currently selected file"), false)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.open_editor(cx);
                                                    }))
                                                    .when(native_document_selected, |button| button.hidden()),
                                            )
                                            .when(native_document_selected, |toolbar| toolbar.child(
                                                native_components::compact_action("native-document-open-default",
                                                    tr(self.settings_menu_locale, "Open with Default Application"), true)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(path) = this.model.active_native_document().map(PathBuf::from) {
                                                            this.open_default_workspace_file(&path, cx);
                                                        }
                                                    }))
                                            )),
                                    ),
                            )
                            .into_any_element();
                        let stacked = mixed_has_secondary && !mixed_split_horizontal;
                        let stacked_secondary_header = (stacked && mixed_secondary_preview.is_some()).then(|| {
                                                div()
                                                    .id("mixed-secondary-stacked-header")
                                                    .flex()
                                                    .flex_col()
                                                    .min_w_0()
                                            .child(
                                                div()
                                                    .id("mixed-secondary-pinned-tab-strip")
                                                    .map(|strip| Self::strip_takes_dropped_files(strip, PaneSlot::Secondary, cx))

                                                    .when(secondary_two_rows, |row| {
                                                        row.h(px(TAB_STRIP_HEIGHT))
                                                            .min_w_0()
                                                            .flex()
                                                            .items_center()
                                                            .bg(rgb(TOOLBAR))
                                                            .border_b_1()
                                                            .border_color(rgb(BORDER))
                                                            .children(chat_in_second.then(|| self.chat_tabs(cx)).flatten())
                                                            .child(div()
                                                                .id("mixed-secondary-stacked-pinned-tabs-scroll")
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .items_center()
                                                                .overflow_x_scroll()
                                                                .pl(px(TAB_STRIP_LEADING_PADDING))
                                                                .children(secondary_pinned_tabs.into_iter().enumerate().map(|(index, tab)| {
                                                                let selected = !covered && mixed_secondary_active.as_ref() == Some(&tab.identity);
                                                                let preview = self.is_preview_tab(&tab.identity);
                                                                Self::render_mixed_tab_chip(
                                                                    index + 512,
                                                                    tab,
                                                                    PaneSlot::Secondary,
                                                                    selected,
                                                                    true, preview,
                                                                    mixed_drag_generation,
                                                                    &self.terminals.sessions,
                                                                    &self.host_pin_snapshots,
                                                                    !self.terminals.session_list_is_stale(),
                                                                    show_agent_task_summaries, self.settings_menu_locale, &open_place,
                                                                    cx,
                                                                )
                                                            })))
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .id("mixed-secondary-toolbar")
                                                    .map(|strip| Self::strip_takes_dropped_files(strip, PaneSlot::Secondary, cx))

                                                    .h(px(TAB_STRIP_HEIGHT))
                                                    .pr_2()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .bg(rgb(TOOLBAR))
                                                    .border_b_1()
                                                    .border_color(rgb(BORDER))
                                                    .children((chat_in_second && !second_two_rows).then(|| self.chat_tabs(cx)).flatten())
                                                    .child(
                                                        div()
                                                            .id("mixed-secondary-tabs-scroll")
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .items_center()
                                                            .overflow_x_scroll()
                                                            .pl(px(TAB_STRIP_LEADING_PADDING))
                                                            .track_scroll(&self.tab_strips[1].0)
                                                            .children(mixed_secondary_tabs.into_iter().enumerate().map(|(index, tab)| {
                                                                let selected = !covered && mixed_secondary_active.as_ref() == Some(&tab.identity);
                                                                let pinned = pinned_ids.contains(&tab.identity);
                                                                let preview = self.is_preview_tab(&tab.identity);
                                                                Self::render_mixed_tab_chip(
                                                                    index, tab, PaneSlot::Secondary, selected, pinned, preview,
                                                                    mixed_drag_generation, &self.terminals.sessions, &self.host_pin_snapshots, !self.terminals.session_list_is_stale(), show_agent_task_summaries, self.settings_menu_locale, &open_place, cx,
                                                                )
                                                            }))
                                                            .child(
                                                                div()
                                                                    .id("mixed-secondary-tabs-empty-area")
                                                                    .flex_1()
                                                                    .min_w(px(40.0))
                                                                    .h(px(TAB_STRIP_HEIGHT - 1.0))
                                                                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                                                                        if event.click_count() == 2 {
                                                                            this.new_editor_in_pane(PaneSlot::Secondary, cx);
                                                                        }
                                                                    }))
                                                                    .on_drop(cx.listener(|this, drag: &MixedTabDrag, window, cx| {
                                                                        this.drop_mixed_tab_on_strip_tail(drag, PaneSlot::Secondary, window, cx);
                                                                    })),
                                                            )

                                                    )
                                                    .child(self.render_tab_strip_chevrons(PaneSlot::Secondary, cx))
                                                    .child({
                                                        let owner = cx.entity().downgrade();
                                                        let refresh_owner = owner.clone();
                                                        let target = PaneAttachGuard::capture(
                                                            self.workspace_generation,
                                                            PaneSlot::Secondary,
                                                            &self.mixed_panes,
                                                        );
                                                        let installed = self.installed_agent_clis.clone();
                                                        icon_button("mixed-secondary-new-tab", UiIcon::Add, tr(self.settings_menu_locale, "New Tab in second pane"), terminal_creating
                                                            && self.terminal_create_pane.as_ref().is_some_and(|pending| pending.target.pane() == PaneSlot::Secondary))
                                                            .w(px(28.0))
                                                            .h(px(28.0))
                                                            .dropdown_menu(Self::kit_new_tab_menu(
                                                                owner,
                                                                target,
                                                                installed,
                                                            ))
                                                            .on_open_change(move |open, _, cx| {
                                                                let _ = refresh_owner.update(cx, |view, cx| {
                                                                    view.native_popup_menu_open = *open;
                                                                    if *open {
                                                                        view.refresh_installed_agent_clis(cx);
                                                                    }
                                                                    cx.notify();
                                                                });
                                                            })
                                                    })
                                                    .child(
                                                        icon_button("mixed-secondary-pane-actions", UiIcon::More, tr(self.settings_menu_locale, "Second pane actions"), false)
                                                            .dropdown_menu(Self::kit_pane_actions_menu(
                                                                cx.entity().downgrade(),
                                                                mixed_secondary_active.clone(),
                                                                mixed_has_secondary,
                                                            ))
                                                            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                                                                view.native_popup_menu_open = *open;
                                                                cx.notify();
                                                            })),
                                                    ),
                                            )
                                                    .into_any_element()
                        });
                        let (shared_chrome, stacked_primary_chrome) = if mixed_has_secondary && !mixed_split_horizontal {
                            (None, Some(primary_chrome))
                        } else {
                            (Some(primary_chrome), None)
                        };
                        if let Some(cover) = cover {
                            let upper = if chat_in_second { stacked_secondary_header } else { stacked_primary_chrome };
                            div()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .children(shared_chrome)
                                .children(upper)
                                .child(cover)
                                .into_any_element()
                        } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .children(shared_chrome)
                            .child(
                                div()
                                    .id("mixed-pane-layout")
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .flex()
                                    .when(mixed_has_secondary && mixed_split_horizontal && !mixed_secondary_first, |pane| pane.flex_row())
                                    .when(mixed_has_secondary && mixed_split_horizontal && mixed_secondary_first, |pane| pane.flex_row_reverse())
                                    .when(!mixed_has_secondary || (!mixed_split_horizontal && !mixed_secondary_first), |pane| pane.flex_col())
                                    .when(mixed_has_secondary && !mixed_split_horizontal && mixed_secondary_first, |pane| pane.flex_col_reverse())
                                    .child(
                                        div()
                                            .id("mixed-primary-pane-wrapper")
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .flex()
                                            .flex_col()
                                            .children(stacked_primary_chrome)
                                            .child(
                                        div()
                                            .id("mixed-primary-pane")
                                            .when(primary_opens_files, |pane| Self::content_takes_dropped_files(pane, PaneSlot::Primary, self.settings_menu_locale, cx))
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .flex()
                                            .flex_col()
                                            .when(!center_is_editor && !show_center_git_conflict && conflict_in_primary.is_none(), |pane| {
                                                pane.bg(rgb(terminal_theme_bg))
                                            })
                            .child(
                                if show_center_git_conflict {
                                    self.render_center_git_conflict(window, cx)
                                } else if self.web_preview_prompt_open
                                    && self.web_preview_prompt_pane == PaneSlot::Primary
                                {
                                    self.render_web_preview_prompt(PaneSlot::Primary, cx)
                                } else if let Some(instance) = conflict_in_primary {
                                    self.render_pinned_git_conflict(instance, window, cx)
                                } else if graph_in_primary {
                                    self.render_center_git_graph((primary_width-4.).max(0.), primary_height, window, cx)
                                } else if let Some(preview) = markdown_in_primary.clone() {
                                    div().flex_1().min_h_0().min_w_0().child(preview).into_any_element()
                                } else if let Some(record) = web_preview_in_primary.clone() {
                                    self.render_native_web_preview_pane(PaneSlot::Primary, record, cx)
                                } else if let Some(instance) = working_diff_in_primary {
                                    self.render_working_diff(instance, cx)
                                } else if let Some(instance) = branch_range_in_primary {
                                    self.render_branch_range_tab(instance, primary_width, window, cx)
                                } else if let Some(instance) = compare_in_primary {
                                    self.render_git_file_compare_center_tab(instance, window, cx)
                                } else if let Some(original) = active_git_original.clone() {
                                    native_git_compare_viewport::compare_toolbar_row("git-original-readonly-view", &["header", "content"])
                                        .id("git-original-readonly-view")
                                        .flex_1().min_h_0().flex().flex_col()
                                        .bg(rgb(BG))
                                        .child(div().px_4().py_2().bg(rgb(PANEL))
                                            .flex().items_center().gap_2()
                                            .child(div().flex_1().min_w_0().text_xs().text_color(rgb(TEXT))
                                                .child(tr_message(locale, &format!("Read-only Git original · {}", original.description()))))
                                            .child(icon_button("git-original-copy-scratch", UiIcon::NewFile,
                                                tr(locale, "Copy this Git revision into a new editable scratch tab"), false)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.copy_git_original_to_scratch(cx);
                                                }))))
                                        .child(div().id("git-original-readonly-scroll")
                                            .flex_1().min_h_0().overflow_y_scroll()
                                            .p_4().text_sm().font_family("JetBrains Mono")
                                            .text_color(rgb(TEXT))
                                            .child(original.snapshot.content))
                                        .into_any_element()
                                } else if native_document_selected {
                                    #[cfg(windows)]
                                    { self.render_native_document_preview(window, cx) }
                                    #[cfg(not(windows))]
                                    { div().into_any_element() }
                                } else if let Some(editor) = editor.clone().filter(|_| !showing_explorer_preview) {
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .when(!center_is_editor, |panel| panel.hidden())
                                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            if this.mixed_panes.focus_pane(PaneSlot::Primary) {
                                                this.active_git_compare_tab = None;
                                                this.active_branch_range_tab = None;
                                                this.active_working_diff = None;
                                                this.markdown_previews.active = None;
                                                this.center_view = CenterView::Editor;
                                                this.save_mixed_pane_layout(cx);
                                                cx.notify();
                                            }
                                        }))
                                        .child(editor)
                                        .into_any_element()
                                } else {
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .when(!center_is_editor, |panel| panel.hidden())
                                        .id("preview-scroll")
                                        .overflow_y_scroll()
                                        .p_4()
                                        .text_sm()
                                        .font_family(terminal_font_family.clone())
                                        .child(content)
                                        .into_any_element()
                                },
                            )
                            .child(if has_terminal_preview {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .when(primary_covers_terminal, |panel| panel.hidden())
                                    .border_t_1()
                                    .border_color(rgb(BORDER))
                                    // Match the VT viewport, including the 12px text inset,
                                    // split gutters and any remaining resize slack.
                                    .bg(rgb(terminal_theme_bg))
                                    // Provider-native history is visible within this exact
                                    // saved Tab above the current, writable Terminal PTY.
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .flex()
                                            .relative()
                                            .bg(rgb(terminal_theme_bg))
                                            .when(terminal_split_horizontal, |layout| layout.flex_row())
                                            .when(!terminal_split_horizontal, |layout| layout.flex_col())
                                            .child(if terminal_is_vt {
                                        div()
                                            .id("terminal-colored-grid")
                                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| if !*hovered { this.leave_terminal_link(PaneSlot::Primary, cx); }))
                                            .relative()
                                            .child(native_terminal_grid_ui::probe_with_top_inset(primary_fit_target.clone(), viewport_observations.clone(), previous_viewport_observations.clone(), self.terminal_resize_signal.clone(), terminal_cell_width_px, terminal_row_height_px, terminal_appearance, terminal_model_reserved_top))
                                            .min_w_0()
                                            .bg(rgb(terminal_theme_bg))
                                            .key_context("AleraGpuiTerminalRaw")
                                            .track_focus(&terminal_keyboard_focus)
                                            .on_drop(cx.listener(|this, drag: &SidebarPathDrag, window, cx| {
                                                this.drop_sidebar_path(drag, PaneSlot::Primary, false, window, cx);
                                            }))
                                            .on_drop(cx.listener(|this, drag: &ExplorerDragBatch, window, cx| {
                                                this.drop_file_paths(drag, PaneSlot::Primary, false, window, cx);
                                            }))
                                            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                                                this.drop_external_paths(paths.paths(), PaneSlot::Primary, false, window, cx);
                                            }))
                                            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                                                if !this.focus_mixed_terminal_pane(PaneSlot::Primary,cx){
                                                    window.prevent_default();cx.stop_propagation();return;
                                                }
                                                let focus = this.terminal_input.read(cx).focus_handle(cx);
                                                window.focus(&focus, cx);
                                            }))
                                            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                                                this.terminal_pointer_up(PaneSlot::Primary,None,cx);
                                                // On Windows GPUI the pointer's default focus
                                                // may win after MouseDown. Reassert the hidden
                                                // IME sink once the click/selection completes.
                                                if !this.mixed_panes.has_secondary()||this.mixed_panes.focused_pane()==PaneSlot::Primary{
                                                    let focus=this.terminal_input.read(cx).focus_handle(cx);
                                                    window.focus(&focus,cx);
                                                }
                                            }))
                                            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                this.terminal_pointer_up(PaneSlot::Primary,None,cx);
                                            }))
                                            .on_mouse_up_out(gpui::MouseButton::Middle,cx.listener(|this,_,_,cx|{this.terminal_pointer_release(PaneSlot::Primary,None,TerminalPointerButton::Middle,cx);}))
                                            .on_mouse_up_out(gpui::MouseButton::Right,cx.listener(|this,_,_,cx|{this.terminal_pointer_release(PaneSlot::Primary,None,TerminalPointerButton::Right,cx);}))
                                            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                                                if this.send_terminal_key_for_pane(PaneSlot::Primary, event, cx) {
                                                    cx.stop_propagation();
                                                }
                                            }))
                                            .on_key_up(cx.listener(|this,event:&gpui::KeyUpEvent,window,cx|{
                                                if this.send_terminal_key_release(PaneSlot::Primary,event,window,cx){cx.stop_propagation();}
                                            }))
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_x_scroll()
                                            .overflow_y_scroll()
                                            .px(px(terminal_appearance.padding_x))
                                            .pt(px(terminal_appearance.padding_y + terminal_model_reserved_top))
                                            .pb(px(terminal_appearance.padding_y))
                                            .font_family(terminal_font_family.clone())
                                            .font_weight(gpui::FontWeight(terminal_appearance.font_weight as f32))
                                            .text_size(px(terminal_font_size))
                                            .whitespace_nowrap()
                                            .child(div()
                                                .absolute()
                                                .left(px(primary_ime_anchor.0))
                                                .top(px(primary_ime_anchor.1))
                                                .w(px(1.0))
                                                .h(px(1.0))
                                                .child(terminal_input.clone()))
                                            .children(terminal_screen_rows.into_iter().enumerate().map(
                                                |(row_index, row)| {
                                                    let (line_selected,word)=terminal_selected_rows.get(row_index).cloned().unwrap_or_default();
                                                    let selected=line_selected;
                                                    let highlights=terminal_search_primary_rows.get(&row_index).into_iter().flatten()
                                                        .filter_map(|(bytes,current)|Some((native_terminal_grid_ui::columns_of(&row,bytes)?,if *current {terminal_search_current} else {terminal_theme_selection})))
                                                        .chain(word.map(|range|(range,terminal_theme_selection))).collect::<Vec<_>>();
                                                    let hit=native_terminal_grid_ui::RowHit::localized(self.settings_menu_locale);
                                                    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                                                    native_terminal_select_smoke::record_row(row_index,&hit,terminal_cell_width_px,terminal_row_height_px);
                                                    let mouse_hit=hit.clone();
                                                    let move_hit=hit.clone();
                                                    let up_hit=hit.clone();
                                                    let wheel_hit=hit.clone();
                                                    let right_hit=hit.clone();
                                                    let middle_hit=hit.clone();
                                                    let right_up=hit.clone();
                                                    let middle_up=hit.clone();
                                                    let columns=row.columns;
                                                    div()
                                                        .id(("terminal-colored-row", row_index))
                                                        .when(self.terminal_link_hovered(PaneSlot::Primary), |row| row.cursor_pointer())
                                                        .whitespace_nowrap()
                                                        .flex_shrink_0()
                                                        .h(px(terminal_font_size * terminal_line_height))
                                                        .line_height(px(terminal_font_size * terminal_line_height))
                                                        .bg(rgb(if selected { terminal_theme_selection } else { terminal_theme_bg }))
                                                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, event:&gpui::MouseDownEvent, window, cx| {
                                                            // Text rows consume the pointer event; explicitly
                                                            // restore the Terminal IME sink, not the old Explorer.
                                                            if !this.focus_mixed_terminal_pane(PaneSlot::Primary,cx){
                                                                window.prevent_default();cx.stop_propagation();return;
                                                            }
                                                            let focus = this.terminal_input.read(cx).focus_handle(cx);
                                                            window.focus(&focus, cx);
                                                            if let Some(sample)=mouse_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                this.terminal_pointer_down(PaneSlot::Primary,sample,event.click_count,event.modifiers,cx);
                                                            }else if event.click_count!=2{this.begin_terminal_line_selection(row_index,cx);}
                                                        }))
                                                        .on_mouse_down(gpui::MouseButton::Right,cx.listener(move|this,event:&gpui::MouseDownEvent,window,cx|{
                                                            if window.is_window_active(){if let Some(sample)=right_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                if this.terminal_pointer_press(PaneSlot::Primary,sample,event.click_count,event.modifiers,TerminalPointerButton::Right,cx){cx.stop_propagation();}
                                                            }}
                                                        }))
                                                        .on_mouse_up(gpui::MouseButton::Right,cx.listener(move|this,event:&gpui::MouseUpEvent,window,cx|{
                                                            let sample=right_up.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor());
                                                            if this.terminal_pointer_release(PaneSlot::Primary,sample,TerminalPointerButton::Right,cx){cx.stop_propagation();}
                                                        }))
                                                        .on_mouse_down(gpui::MouseButton::Middle,cx.listener(move|this,event:&gpui::MouseDownEvent,window,cx|{
                                                            if window.is_window_active(){if let Some(sample)=middle_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                if this.terminal_pointer_press(PaneSlot::Primary,sample,event.click_count,event.modifiers,TerminalPointerButton::Middle,cx){cx.stop_propagation();}
                                                            }}
                                                        }))
                                                        .on_mouse_up(gpui::MouseButton::Middle,cx.listener(move|this,event:&gpui::MouseUpEvent,window,cx|{
                                                            let sample=middle_up.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor());
                                                            if this.terminal_pointer_release(PaneSlot::Primary,sample,TerminalPointerButton::Middle,cx){cx.stop_propagation();}
                                                        }))
                                                        .on_mouse_move(cx.listener(move|this,event:&gpui::MouseMoveEvent,window,cx|{
                                                            if window.is_window_active(){if let Some(sample)=move_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                let button=match event.pressed_button{Some(gpui::MouseButton::Left)=>Some(TerminalPointerButton::Left),Some(gpui::MouseButton::Right)=>Some(TerminalPointerButton::Right),Some(gpui::MouseButton::Middle)=>Some(TerminalPointerButton::Middle),None=>None,_=>return};
                                                                this.terminal_pointer_move(PaneSlot::Primary,sample,button,event.modifiers,cx);
                                                            }}
                                                        }))
                                                        .on_scroll_wheel(cx.listener(move|this,event:&gpui::ScrollWheelEvent,window,cx|{
                                                            if let Some(sample)=wheel_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                let lines=native_terminal_grid_ui::wheel_lines(event,terminal_row_height_px);
                                                                if this.terminal_pointer_wheel(PaneSlot::Primary,sample,lines,event.modifiers,cx){cx.stop_propagation();}
                                                            }
                                                        }))
                                                        .on_mouse_up(gpui::MouseButton::Left,cx.listener(move|this,event:&gpui::MouseUpEvent,window,cx|{
                                                            let sample=up_hit.pointer_sample(event.position,row_index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor());
                                                            this.terminal_pointer_up(PaneSlot::Primary,sample,cx);
                                                        }))
                                                        .child(
                                                            native_terminal_grid_ui::row_with_hit(
                                                                row, terminal_cell_width_px, terminal_row_height_px,
                                                                terminal_font_size, terminal_theme_bg, selected, terminal_appearance,Some(hit),highlights,
                                                            ),
                                                        )
                                                },
                                            ))
                                            .context_menu(Self::kit_terminal_context_menu(
                                                cx.entity().downgrade(),
                                                PaneSlot::Primary,
                                            ))
                                    } else {
                                        div()
                                            .id("terminal-output-scroll")
                                            .relative()
                                            .child(native_terminal_grid_ui::probe_with_top_inset(primary_fit_target.clone(), viewport_observations.clone(), previous_viewport_observations.clone(), self.terminal_resize_signal.clone(), terminal_cell_width_px, terminal_row_height_px, terminal_appearance, terminal_model_reserved_top))
                                            .min_w_0()
                                            .min_h_0()
                                            .bg(rgb(terminal_theme_bg))
                                            .text_color(rgb(terminal_theme_fg))
                                            .key_context("AleraGpuiTerminalRaw")
                                            .track_focus(&terminal_keyboard_focus)
                                            .on_drop(cx.listener(|this, drag: &SidebarPathDrag, window, cx| {
                                                this.drop_sidebar_path(drag, PaneSlot::Primary, false, window, cx);
                                            }))
                                            .on_drop(cx.listener(|this, drag: &ExplorerDragBatch, window, cx| {
                                                this.drop_file_paths(drag, PaneSlot::Primary, false, window, cx);
                                            }))
                                            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                                                this.drop_external_paths(paths.paths(), PaneSlot::Primary, false, window, cx);
                                            }))
                                            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                                                if !this.focus_mixed_terminal_pane(PaneSlot::Primary,cx){
                                                    window.prevent_default();cx.stop_propagation();return;
                                                }
                                                window.focus(&this.terminal_input.read(cx).focus_handle(cx), cx);
                                            }))
                                            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                                                if !this.mixed_panes.has_secondary()||this.mixed_panes.focused_pane()==PaneSlot::Primary{
                                                    let focus=this.terminal_input.read(cx).focus_handle(cx);
                                                    window.focus(&focus,cx);
                                                }
                                            }))
                                            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                                                if this.send_terminal_key_for_pane(PaneSlot::Primary, event, cx) {
                                                    cx.stop_propagation();
                                                }
                                            }))
                                            .on_key_up(cx.listener(|this,event:&gpui::KeyUpEvent,window,cx|{
                                                if this.send_terminal_key_release(PaneSlot::Primary,event,window,cx){cx.stop_propagation();}
                                            }))
                                            .flex_1()
                                            .min_h_0()
                                            .flex()
                                            .flex_col()
                                            .overflow_hidden()
                                            .px(px(terminal_appearance.padding_x))
                                            .pt(px(terminal_appearance.padding_y + terminal_model_reserved_top))
                                            .pb(px(terminal_appearance.padding_y))
                                            .font_family(terminal_font_family.clone())
                                            .font_weight(gpui::FontWeight(terminal_appearance.font_weight as f32))
                                            .text_size(px(terminal_font_size))
                                            .child(terminal_input)
                                            .child(self.render_terminal_transcript(primary_transcript_target, "primary-transcript", cx))
                                            .context_menu(Self::kit_terminal_context_menu(
                                                cx.entity().downgrade(),
                                                PaneSlot::Primary,
                                            ))
                                            })
                                            .child(self.render_legacy_terminal_preview(
                                                terminal_secondary_output,
                                                inner_fit_target.clone(),
                                                viewport_observations.clone(),
                                                previous_viewport_observations.clone(),
                                                self.terminal_resize_signal.clone(),
                                                native_workbench_terminal_render::LegacyTerminalPreviewStyle {
                                                    terminal_split_horizontal,
                                                    terminal_font_family: &terminal_font_family,
                                                    terminal_font_size,
                                                    terminal_line_height,
                                                    terminal_cell_width_px,
                                                    terminal_row_height_px,
                                                    terminal_appearance,
                                                    terminal_theme_bg,
                                                    terminal_theme_fg,
                                                    terminal_theme_selection,
                                                },
                                                cx,
                                            ))
                                            .children(self.render_terminal_corner_tools(PaneSlot::Primary, cx))
                                            .children(self.render_terminal_model_chip(PaneSlot::Primary, cx))
                                            .children(self.render_terminal_model_panel(PaneSlot::Primary, cx))
                                            .children(self.render_terminal_session_state(PaneSlot::Primary, cx))
                                            .children(self.render_mobile_driver_overlay(PaneSlot::Primary, 12.0, cx).or_else(|| self.render_lost_agent_notice(PaneSlot::Primary, 12.0, cx)).map(|overlay| {
                                                // An inner split shares this container; stay over the first half.
                                                div().absolute().top_0().left_0()
                                                    .when(terminal_split_horizontal && self.terminal_panes.secondary.is_some(), |slot| slot.w(gpui::relative(0.5)))
                                                    .when(!(terminal_split_horizontal && self.terminal_panes.secondary.is_some()), |slot| slot.w_full())
                                                    .child(overlay)
                                            })),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    // Last, because a later flex() would show the panel again.
                                    .when(primary_covers_terminal, |panel| panel.hidden())
                                    .items_center()
                                    .justify_center()
                                    .bg(rgb(BG))
                                    .text_sm()
                                    .text_color(rgb(TEXT))
                                    .child(tr(self.settings_menu_locale, "No tab selected"))
                                    .into_any_element()
                            })
                            .children(self.render_terminal_tool(PaneSlot::Primary, cx)),
                                            )
                                    )
                                    .child(if let Some((_, preview)) = mixed_secondary_preview {
                                        div()
                                            .id("mixed-secondary-pane")
                                            .when(secondary_opens_files, |pane| Self::content_takes_dropped_files(pane, PaneSlot::Secondary, self.settings_menu_locale, cx))
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .flex()
                                            .flex_col()
                                            .when(mixed_split_horizontal && !mixed_secondary_first, |pane| pane.border_l_1())
                                            .when(mixed_split_horizontal && mixed_secondary_first, |pane| pane.border_r_1())
                                            .when(!mixed_split_horizontal && !mixed_secondary_first, |pane| pane.border_t_1())
                                            .when(!mixed_split_horizontal && mixed_secondary_first, |pane| pane.border_b_1())
                                            .border_color(rgb(BORDER))
                                            // Stacked panes keep their own header; horizontal
                                            // panes share the aligned header above this split.
                                            .child(if mixed_split_horizontal {
                                                div().h(px(0.0)).into_any_element()
                                            } else {
                                                stacked_secondary_header.unwrap_or_else(|| div().into_any_element())
                                            })
                                            .child(if graph_in_secondary {
                                                self.render_center_git_graph((primary_width-4.).max(0.), secondary_workbench_height, window, cx)
                                            } else if self.web_preview_prompt_open
                                                && self.web_preview_prompt_pane == PaneSlot::Secondary
                                            {
                                                self.render_web_preview_prompt(PaneSlot::Secondary, cx)
                                            } else if let Some(instance) = conflict_in_secondary {
                                                self.render_pinned_git_conflict(instance, window, cx)
                                            } else if let Some(preview) = markdown_in_secondary.clone() {
                                                div().flex_1().min_h_0().min_w_0().child(preview).into_any_element()
                                            } else if let Some(record) = web_preview_in_secondary.clone() {
                                                self.render_native_web_preview_pane(PaneSlot::Secondary, record, cx)
                                            } else if let Some(instance) = working_diff_in_secondary {
                                                self.render_working_diff(instance, cx)
                                            } else if let Some(instance) = branch_range_in_secondary {
                                                self.render_branch_range_tab(instance, primary_width, window, cx)
                                            } else if let Some(instance) = compare_in_secondary {
                                                self.render_git_file_compare_center_tab(instance, window, cx)
                                            } else if let Some(editor) = secondary_native_editor {
                                                div()
                                                    .id("mixed-secondary-editor")
                                                    .flex_1()
                                                    .min_h_0()
                                                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                        if this.mixed_panes.focus_pane(PaneSlot::Secondary) {
                                                            this.active_git_compare_tab = None;
                                                            this.active_branch_range_tab = None;
                                                            this.active_working_diff = None;
                                                            this.markdown_previews.active = None;
                                                            this.center_view = CenterView::Editor;
                                                            this.save_mixed_pane_layout(cx);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(editor)
                                                    .into_any_element()
                                            } else {
                                                div().relative().flex_1().min_h_0().min_w_0().flex().flex_col()
                                                    .child(div()
                                                    .id("mixed-secondary-content")
                                                    .relative()
                                                     .child(native_terminal_grid_ui::probe_with_top_inset(mixed_fit_target.clone(), viewport_observations.clone(), previous_viewport_observations.clone(), self.terminal_resize_signal.clone(), terminal_cell_width_px, terminal_row_height_px, terminal_appearance, secondary_terminal_model_reserved_top))
                                                    .flex_1()
                                                    .min_h_0()
                                                    .min_w_0()
                                                    .bg(rgb(terminal_theme_bg))
                                                    .text_color(rgb(terminal_theme_fg))
                                                    .when(mixed_split_horizontal, |panel| panel.border_t_1())
                                                    .border_color(rgb(BORDER))
                                                    .key_context("AleraGpuiTerminalRaw")
                                                    .track_focus(&secondary_terminal_keyboard_focus)
                                                    .on_drop(cx.listener(|this, drag: &SidebarPathDrag, window, cx| {
                                                        this.drop_sidebar_path(drag, PaneSlot::Secondary, false, window, cx);
                                                    }))
                                                    .on_drop(cx.listener(|this, drag: &ExplorerDragBatch, window, cx| {
                                                        this.drop_file_paths(drag, PaneSlot::Secondary, false, window, cx);
                                                    }))
                                                    .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                                                        this.drop_external_paths(paths.paths(), PaneSlot::Secondary, false, window, cx);
                                                    }))
                                                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, _, window, cx| {
                                                        if !mixed_secondary_host.as_ref().is_some_and(|t|this.mixed_panes.active_in(PaneSlot::Secondary)==Some(&WorkbenchTabIdentity::Host(t.clone()))&&this.terminals.index_for_context(t).is_some())
                                                            ||!this.focus_mixed_terminal_pane(PaneSlot::Secondary,cx){
                                                            window.prevent_default();cx.stop_propagation();return;
                                                        }
                                                        window.focus(&this.secondary_terminal_input.read(cx).focus_handle(cx),cx);
                                                    }))
                                                    .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| {
                                                        this.terminal_pointer_up(PaneSlot::Secondary,None,cx);
                                                        if this.mixed_panes.focused_pane() == PaneSlot::Secondary {
                                                            window.focus(&this.secondary_terminal_input.read(cx).focus_handle(cx), cx);
                                                        }
                                                    }))
                                                    .on_mouse_up_out(gpui::MouseButton::Left,cx.listener(|this,_,_,cx|this.terminal_pointer_up(PaneSlot::Secondary,None,cx)))
                                                    .on_mouse_up_out(gpui::MouseButton::Middle,cx.listener(|this,_,_,cx|{this.terminal_pointer_release(PaneSlot::Secondary,None,TerminalPointerButton::Middle,cx);}))
                                                    .on_mouse_up_out(gpui::MouseButton::Right,cx.listener(|this,_,_,cx|{this.terminal_pointer_release(PaneSlot::Secondary,None,TerminalPointerButton::Right,cx);}))
                                                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                                                        let authorized = mixed_secondary_key_target.as_ref().is_some_and(|target| {
                                                            this.terminals.index_for_context(target) == this.terminals.active_tab
                                                        });
                                                        if authorized && this.send_terminal_key_for_pane(PaneSlot::Secondary, event, cx) {
                                                            cx.stop_propagation();
                                                        }
                                                    }))
                                                    .on_key_up(cx.listener(|this,event:&gpui::KeyUpEvent,window,cx|{
                                                        if this.send_terminal_key_release(PaneSlot::Secondary,event,window,cx){cx.stop_propagation();}
                                                    }))
                                                    .when(mixed_secondary_transcript_target.is_none(), |pane| pane.overflow_x_scroll().overflow_y_scroll())
                                                    .when(mixed_secondary_transcript_target.is_some(), |pane| pane.flex().flex_col().overflow_hidden())
                                                    .px(px(terminal_appearance.padding_x))
                                                    .pt(px(terminal_appearance.padding_y + secondary_terminal_model_reserved_top))
                                                    .pb(px(terminal_appearance.padding_y))
                                                    .font_family(terminal_font_family.clone())
                                                    .font_weight(gpui::FontWeight(terminal_appearance.font_weight as f32))
                                                    .text_size(px(terminal_font_size))
                                                    .child(div()
                                                        .absolute()
                                                        .left(px(secondary_ime_anchor.0))
                                                        .top(px(secondary_ime_anchor.1))
                                                        .w(px(1.0))
                                                        .h(px(1.0))
                                                        .child(secondary_terminal_input))
                                                    .child(if let Some(rows) = mixed_secondary_vt_rows {
                                                        div()
                                                            .id("mixed-secondary-colored-grid")
                                                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| if !*hovered { this.leave_terminal_link(PaneSlot::Secondary, cx); }))
                                                            .flex()
                                                            .flex_col()
                                                            .whitespace_nowrap()
                                                            .children(rows.into_iter().enumerate().map(|(index, row)| {
                                                                let (line_selected,word)=terminal_secondary_selected_rows.get(index).cloned().unwrap_or_default();
                                                                let selected=line_selected;
                                                    let highlights=terminal_search_secondary_rows.get(&index).into_iter().flatten()
                                                        .filter_map(|(bytes,current)|Some((native_terminal_grid_ui::columns_of(&row,bytes)?,if *current {terminal_search_current} else {terminal_theme_selection})))
                                                        .chain(word.map(|range|(range,terminal_theme_selection))).collect::<Vec<_>>();
                                                                let hit=native_terminal_grid_ui::RowHit::localized(self.settings_menu_locale);
                                                                let mouse_hit=hit.clone();
                                                                let move_hit=hit.clone();
                                                                let up_hit=hit.clone();
                                                                let wheel_hit=hit.clone();
                                                                let right_hit=hit.clone();
                                                                let middle_hit=hit.clone();
                                                                let right_up=hit.clone();
                                                                let middle_up=hit.clone();
                                                                let columns=row.columns;
                                                                div()
                                                                    .id(("mixed-secondary-colored-row", index))
                                                                    .when(self.terminal_link_hovered(PaneSlot::Secondary), |row| row.cursor_pointer())
                                                                    .whitespace_nowrap()
                                                                    .flex_shrink_0()
                                                                    .h(px(terminal_font_size * terminal_line_height))
                                                                    .line_height(px(terminal_font_size * terminal_line_height))
                                                                    .bg(rgb(if selected { terminal_theme_selection } else { terminal_theme_bg }))
                                                                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, event:&gpui::MouseDownEvent, window, cx| {
                                                                        if !this.focus_mixed_terminal_pane(PaneSlot::Secondary,cx){
                                                                            window.prevent_default();cx.stop_propagation();return;
                                                                        }
                                                                        window.focus(&this.secondary_terminal_input.read(cx).focus_handle(cx),cx);
                                                                        if let Some(sample)=mouse_hit.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                            this.terminal_pointer_down(PaneSlot::Secondary,sample,event.click_count,event.modifiers,cx);
                                                                        }else if event.click_count!=2{this.begin_terminal_line_selection_for_pane(PaneSlot::Secondary,index,cx);}
                                                                    }))
                                                                    .on_mouse_down(gpui::MouseButton::Right,cx.listener(move|this,event:&gpui::MouseDownEvent,window,cx|{
                                                                        if window.is_window_active(){if let Some(sample)=right_hit.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                            if this.terminal_pointer_press(PaneSlot::Secondary,sample,event.click_count,event.modifiers,TerminalPointerButton::Right,cx){cx.stop_propagation();}
                                                                        }}
                                                                    }))
                                                                    .on_mouse_up(gpui::MouseButton::Right,cx.listener(move|this,event:&gpui::MouseUpEvent,window,cx|{
                                                                        let sample=right_up.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor());
                                                                        if this.terminal_pointer_release(PaneSlot::Secondary,sample,TerminalPointerButton::Right,cx){cx.stop_propagation();}
                                                                    }))
                                                                    .on_mouse_down(gpui::MouseButton::Middle,cx.listener(move|this,event:&gpui::MouseDownEvent,window,cx|{
                                                                        if window.is_window_active(){if let Some(sample)=middle_hit.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                            if this.terminal_pointer_press(PaneSlot::Secondary,sample,event.click_count,event.modifiers,TerminalPointerButton::Middle,cx){cx.stop_propagation();}
                                                                        }}
                                                                    }))
                                                                    .on_mouse_up(gpui::MouseButton::Middle,cx.listener(move|this,event:&gpui::MouseUpEvent,window,cx|{
                                                                        let sample=middle_up.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor());
                                                                        if this.terminal_pointer_release(PaneSlot::Secondary,sample,TerminalPointerButton::Middle,cx){cx.stop_propagation();}
                                                                    }))
                                                                    .on_mouse_move(cx.listener(move|this,event:&gpui::MouseMoveEvent,window,cx|{
                                                                        if window.is_window_active(){if let Some(sample)=move_hit.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                            let button=match event.pressed_button{Some(gpui::MouseButton::Left)=>Some(TerminalPointerButton::Left),Some(gpui::MouseButton::Right)=>Some(TerminalPointerButton::Right),Some(gpui::MouseButton::Middle)=>Some(TerminalPointerButton::Middle),None=>None,_=>return};
                                                                            this.terminal_pointer_move(PaneSlot::Secondary,sample,button,event.modifiers,cx);
                                                                        }}
                                                                    }))
                                                                    .on_scroll_wheel(cx.listener(move|this,event:&gpui::ScrollWheelEvent,window,cx|{
                                                                        if let Some(sample)=wheel_hit.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor()){
                                                                            let lines=native_terminal_grid_ui::wheel_lines(event,terminal_row_height_px);
                                                                            if this.terminal_pointer_wheel(PaneSlot::Secondary,sample,lines,event.modifiers,cx){cx.stop_propagation();}
                                                                        }
                                                                    }))
                                                                    .on_mouse_up(gpui::MouseButton::Left, cx.listener(move|this,event:&gpui::MouseUpEvent,window,cx| {
                                                                        let sample=up_hit.pointer_sample(event.position,index,terminal_cell_width_px,terminal_row_height_px,columns,window.scale_factor());
                                                                        this.terminal_pointer_up(PaneSlot::Secondary,sample,cx);
                                                                    }))
                                                                    .child(
                                                                        native_terminal_grid_ui::row_with_hit(
                                                                            row, terminal_cell_width_px, terminal_row_height_px,
                                                                            terminal_font_size, terminal_theme_bg, selected, terminal_appearance,Some(hit),highlights,
                                                                        ),
                                                                    )
                                                            }))
                                                            .into_any_element()
                                                    } else if mixed_secondary_transcript_target.is_some() {
                                                        self.render_terminal_transcript(mixed_secondary_transcript_target, "mixed-secondary-transcript", cx)
                                                    } else {
                                                        div()
                                                            .id("mixed-secondary-plain-text")
                                                            .child(preview)
                                                            .into_any_element()
                                                    })
                                                    .context_menu(Self::kit_terminal_context_menu(
                                                        cx.entity().downgrade(),
                                                        PaneSlot::Secondary,
                                                    ))
                                                    .into_any_element())
                                                    .children(self.render_terminal_corner_tools(PaneSlot::Secondary, cx))
                                                    .children(self.render_terminal_model_chip(PaneSlot::Secondary, cx))
                                                    .children(self.render_terminal_model_panel(PaneSlot::Secondary, cx))
                                                    .children(self.render_terminal_session_state(PaneSlot::Secondary, cx))
                                                    .children(self.render_mobile_driver_overlay(PaneSlot::Secondary, 12.0, cx))
                                                    .children(self.render_lost_agent_notice(PaneSlot::Secondary, 12.0, cx))
                                                    .into_any_element()
                                            })
                                            .children(self.render_terminal_tool(PaneSlot::Secondary, cx))
                                            .into_any_element()
                                    } else {
                                        div().h(px(0.0)).into_any_element()
                                    }),
                            )
                        .into_any_element()
                        }
                        }
                    ))
                    .child(self.render_projects_resize_handle(cx))
                    .child(self.render_projects_sidebar(
                        projects_width - PROJECTS_COLLAPSED_WIDTH,
                        workspace_root,
                        show_agent_task_summaries,
                        agent_inventory_current,
                        active_sidebar_session,
                        cx,
                    ))
                    .child(self.render_projects_rail(cx)),
            )
            .child(self.render_status_bar(cx))
            .when(self.global_agent_inspector.is_some(), |root| {
                root.child(native_global_agents_ui::inspector_overlay(self, cx))
            })
            .children(self.management_panel.clone().filter(|panel| !panel.read(cx).is_floating()))
            .when(self.execution_plans.is_open(), |root| root.child(self.execution_plans_panel(window, cx)))
            .children(self.render_status_branch_row_menu())
            .child(self.toasts.clone())
    }
}

#[cfg(windows)]
fn install_native_windows_app_identity() {
    // The Flutter desktop keeps dev.leynier.alera (or .dev) as its single-
    // instance identifier. Native must use its own taskbar/shortcut grouping.
    // shell32 is part of Windows, so this adds no new Rust dependencies.
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }
    use alera_gpui_desktop::edition::NATIVE_WINDOWS_APP_ID;
    let utf16 = NATIVE_WINDOWS_APP_ID
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let hr = unsafe { SetCurrentProcessExplicitAppUserModelID(utf16.as_ptr()) };
    if hr < 0 {
        eprintln!("Alera Native: Windows AppUserModelID could not be set (HRESULT {hr:#x})");
    }
}

/// Opt-in cold-start phase timings. Normal releases never emit these logs,
/// and no workspace path, Session ID or Agent message is included.
fn trace_native_startup(started: Instant, stage: &'static str) {
    native_diagnostics::record(native_diagnostics::Level::Debug, stage);
    if std::env::var_os("ALERA_GPUI_STARTUP_TRACE").is_some() {
        eprintln!(
            "ALERA_GPUI_STARTUP stage={stage} elapsed_ms={}",
            started.elapsed().as_millis(),
        );
    }
}

fn main() {
    #[cfg(windows)]
    if let Some(code) = alera_native_preview::dispatch_worker(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    let startup_started = Instant::now();
    let native_preview_smoke = cfg!(all(
        windows,
        feature = "workbench-graph-smoke",
        debug_assertions
    )) && std::env::var("ALERA_GPUI_NATIVE_PREVIEW_SMOKE").as_deref()
        == Ok("1");
    let graph_smoke = native_preview_smoke
        || (cfg!(all(feature = "workbench-graph-smoke", debug_assertions))
            && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref() == Ok("1"));
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let graph_fixture = if graph_smoke {
        Some(Arc::new(
            native_git_graph_workbench_smoke::Fixture::new().expect("create isolated Git fixture"),
        ))
    } else {
        None
    };
    // Workspace switches look for a CLI next to this program, which would
    // serve the user's own running Host. Suites that need one name it.
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    if let Some(fixture) = &graph_fixture {
        std::env::set_var("ALERA_CLI_PATH", fixture.root.join("no-production-cli"));
    }
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let smoke_exit = Arc::new(std::sync::atomic::AtomicI32::new(1));
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let smoke_result = smoke_exit.clone();
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let smoke_fixture = graph_fixture.clone();
    #[cfg(windows)]
    if !graph_smoke {
        install_native_windows_app_identity();
    }
    // Only this process registers its ephemeral class factory. Persistent
    // registry/Start Menu registration remains an explicit Native-only action.
    #[cfg(windows)]
    let _native_toast_com = if graph_smoke {
        None
    } else {
        match alera_gpui_desktop::native_toast_activation::NativeToastComRegistration::register() {
            Ok(registration) => Some(registration),
            Err(error) => {
                eprintln!("Alera Native: Windows toast COM activation unavailable: {error}");
                None
            }
        }
    };
    let session_store = if graph_smoke {
        None
    } else {
        PreviewSessionStore::platform_default()
    };
    // Windows COM LocalServer32 may launch with -Embedding instead of a
    // workspace argument. It must not be opened as a relative project path.
    let launch_arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let toast_activated_launch = launch_arguments.iter().any(|argument| {
        let arg = argument.to_string_lossy();
        arg.eq_ignore_ascii_case("-ToastActivated")
    });
    if toast_activated_launch {
        eprintln!("Alera Native: started for Windows Action Center toast activation");
    }
    let selected_root = launch_arguments
        .into_iter()
        .find(|argument| {
            let arg = argument.to_string_lossy();
            !arg.eq_ignore_ascii_case("-Embedding")
                && !arg.eq_ignore_ascii_case("/Embedding")
                && !arg.eq_ignore_ascii_case("-ToastActivated")
        })
        .map(std::path::PathBuf::from)
        .or_else(|| {
            session_store.as_ref().and_then(|store| {
                store.last_workspace().unwrap_or_else(|error| {
                    eprintln!("Alera GPUI: cannot load last workspace: {error}");
                    None
                })
            })
        });
    // A fallback cwd or notification launch is not an explicit Workspace.
    let open_initial_terminal = !graph_smoke && selected_root.is_some() && !toast_activated_launch;
    let root = selected_root
        .or_else(|| {
            if toast_activated_launch {
                std::env::var_os("USERPROFILE").map(std::path::PathBuf::from)
            } else {
                None
            }
        })
        .unwrap_or_else(|| std::env::current_dir().expect("current working directory"));
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    let root = graph_fixture
        .as_ref()
        .map(|fixture| fixture.root.clone())
        .unwrap_or(root);
    let model = match WorkbenchModel::new(root) {
        Ok(model) => model,
        Err(error) => {
            eprintln!("Alera GPUI: unable to open workspace: {error}");
            std::process::exit(1);
        }
    };
    trace_native_startup(startup_started, "workspace_model_initialized");
    // Preview tabs read workspace files. Doing that before the window existed
    // stalled cold start for seconds when the disk was slow. The read now
    // starts after the window is created. A malformed snapshot is still left
    // on disk: the deferred path saves only after a successful restore.
    trace_native_startup(startup_started, "preview_session_deferred");
    let runtime_bridge = if graph_smoke {
        None
    } else {
        RuntimeCliBridge::discover().ok()
    };
    let recent_workspaces = session_store
        .as_ref()
        .and_then(|store| store.recent_workspaces().ok())
        .filter(|roots| !roots.is_empty())
        .unwrap_or_else(|| vec![model.root().to_path_buf()]);
    let saved_projects = session_store
        .as_ref()
        .and_then(|store| store.saved_projects().ok())
        .unwrap_or_default();
    let native_settings_store = session_store
        .as_ref()
        .map(|store| NativeSettingsStore::new(store.state_dir()));
    let (native_settings, native_settings_error) = match native_settings_store.as_ref() {
        Some(store) => match store.read() {
            Ok(settings) => (settings, None),
            Err(error) => (NativeSettings::default(), Some(error.to_string())),
        },
        None => (
            NativeSettings::default(),
            Some("Native state directory unavailable".into()),
        ),
    };
    if !graph_smoke {
        if let Some(store) = session_store.as_ref() {
            native_diagnostics::init(
                store.state_dir().join("logs"),
                native_settings.diagnostics_log_level,
            );
            native_diagnostics::record(native_diagnostics::Level::Info, "app.started");
            if native_settings_error.is_some() {
                native_diagnostics::record(
                    native_diagnostics::Level::Warning,
                    "settings.load_failed",
                );
            }
            if runtime_bridge.is_none() {
                native_diagnostics::record(
                    native_diagnostics::Level::Warning,
                    "runtime.cli_missing",
                );
            }
        }
    }
    // Do not spawn Git just to find a PR link before the Native window opens.
    // The review URL is discovered on a background worker after first paint.
    let initial_review_url: Option<String> = None;
    let initial_visibility = ExplorerVisibilityOptions {
        show_ignored: native_settings.explorer_show_ignored,
        show_hidden: native_settings.explorer_show_hidden,
    };

    let initial_native_scrollback_lines = native_settings.terminal_scrollback_lines as usize;
    let terminal_engine_ui =
        native_terminal_engine_ui::TerminalEngineUi::new(session_store.as_ref().map(|store| {
            alera_gpui_desktop::terminal_engine_preference::TerminalEngineStore::new(
                store.state_dir(),
            )
        }));
    let initial_terminal_backend = terminal_engine_ui.startup_policy();
    trace_native_startup(startup_started, "settings_and_cli_discovered");

    gpui_kit::application()
        // Match Classic's Lucide action set in addition to Codicon Git glyphs.
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            native_workbench_window_setup::initialize_application(cx, startup_started);
            let options = native_workbench_window_setup::initial_window_options(
                cx,
                graph_smoke,
                native_preview_smoke,
            );
            let (_handle, _view) = gpui_kit::open_window(options, cx, |window, cx| {
                let start = WorkbenchStart {
                    quiet: graph_smoke,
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
                };
                let view = cx.new(|cx| workbench_state(start, window, cx));
                // Only the settings recorder and the focused search modal's
                // bare navigation keys run before Kit's versioned keymap.
                // Detached windows and normal editing keep native dispatch.
                let recorder = view.downgrade();
                let recorder_window = window.window_handle();
                cx.intercept_keystrokes(move |event, window, cx| {
                    if window.window_handle() != recorder_window {
                        return;
                    }
                    let Some(owner) = recorder.upgrade() else {
                        return;
                    };
                    if event.keystroke.key.eq_ignore_ascii_case("escape") {
                        let _ = owner.update(cx, |view, cx| {
                            if view.native_context_menu_open || view.native_popup_menu_open {
                                view.native_context_menu_open = false;
                                view.native_popup_menu_open = false;
                                cx.notify();
                            }
                        });
                    }
                    let recording = owner.read(cx).keyboard_recording.is_some();
                    let handled = if recording {
                        owner.update(cx, |view, cx| view.capture_keyboard_recording(event, cx))
                    } else if let Some(key) = quick_open_ui::search_navigation_key(&event.keystroke)
                    {
                        owner.update(cx, |view, cx| {
                            view.handle_committed_file_picker_navigation(key, window, cx)
                                || view.handle_palette_navigation(key, window, cx)
                                || view.handle_quick_open_navigation(key, window, cx)
                        })
                    } else if quick_open_ui::quick_open_beside_key(&event.keystroke) {
                        owner.update(cx, |view, cx| {
                            view.handle_quick_open_beside_enter(window, cx)
                        })
                    } else {
                        false
                    };
                    if handled {
                        cx.stop_propagation();
                    }
                })
                .detach();
                view.update(cx, |view, cx| {
                    // Each GPUI input surface shares one Windows HWND; a
                    // logical focus switch does not emit WM_KILLFOCUS.
                    for (pane, input) in [
                        (PaneSlot::Primary, view.terminal_input.clone()),
                        (PaneSlot::Secondary, view.secondary_terminal_input.clone()),
                    ] {
                        let focus = input.read(cx).focus_handle(cx);
                        cx.on_focus_in(&focus, window, move |view, window, cx| {
                            if window.is_window_active() {
                                view.terminal_focus_changed(pane, true, cx);
                            }
                        })
                        .detach();
                        cx.on_blur(&focus, window, move |view, _, cx| {
                            view.terminal_focus_changed(pane, false, cx);
                            let input = match pane {
                                PaneSlot::Primary => &view.terminal_input,
                                PaneSlot::Secondary => &view.secondary_terminal_input,
                            };
                            if input.read(cx).composing() {
                                let result = win_ime::cancel_focused_composition();
                                if std::env::var_os("ALERA_GPUI_TSF_TRACE").is_some() {
                                    eprintln!("Alera GPUI TSF: blur cancel={result:?}");
                                }
                            }
                            // A late blur for A must not clear B's new preedit.
                            input.update(cx, |input, cx| input.clear(cx));
                        })
                        .detach();
                    }
                    // All visible form controls now own their composition
                    // cancellation through the standard Input / Textarea adapter.
                    if graph_smoke {
                        return;
                    }
                    view.restore_git_repository(cx);
                    view.restore_keep_alive(cx);
                    view.start_terminal_polling(window.window_handle(), cx);
                    view.start_pull_request_monitor(cx);
                    view.start_archive_sweep(cx);
                    view.start_remote_hosts_polling(cx);
                    view.start_agent_activity_polling(cx);
                    view.refresh_resources(cx);
                    // Restore saved Host tab previews immediately after
                    // Native window startup, rather than waiting for the
                    // first 1.5s housekeeping session-list tick.
                    // Uses authenticated CLI --no-start; no PTY is minted.
                    view.refresh_terminals(cx);
                    // Terminal inventory is the only startup request
                    // needed immediately to reconnect visible Host tabs.
                    // Let the initial window paint before launching several
                    // independent Git/Host CLI jobs on Windows.
                    let generation = view.workspace_generation;
                    cx.spawn(async move |view, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(180))
                            .await;
                        if view
                            .update(cx, |view, cx| {
                                if view.workspace_generation != generation {
                                    return;
                                }
                                view.refresh_project_tree(cx);
                                view.refresh_worktrees(cx);
                                view.start_git_watch(cx);
                                view.refresh_git(cx);
                                view.discover_review_url_in_background(cx);
                            })
                            .is_err()
                        {
                            return;
                        }
                        // Less-visible optional metadata must not compete
                        // with the first Terminal reconnect and editor
                        // restoration for startup CPU, disk and memory.
                        cx.background_executor()
                            .timer(Duration::from_millis(220))
                            .await;
                        view.update(cx, |view, cx| {
                            if view.workspace_generation == generation {
                                view.refresh_shared_git_favorites(cx);
                                view.refresh_agent_profiles(cx);
                            }
                            // Window-global discovery and MCP bridge startup must
                            // survive an early workspace switch.
                            view.refresh_installed_agent_clis(cx);
                            view.connect_mcp_ui_bridge(cx);
                        })
                        .ok();
                    })
                    .detach();
                });
                view
            })
            .expect("create native GPUI desktop window");
            trace_native_startup(startup_started, "native_window_created");
            if !graph_smoke {
                let owner = _view.downgrade();
                if let Err(error) = _handle.update(cx, |_, window, cx| {
                    #[cfg(windows)]
                    if let Err(error) = native_tray::install(window) {
                        eprintln!("Alera Native: system tray unavailable: {error}");
                    }
                    #[cfg(windows)]
                    if let Some(owner) = owner.upgrade() {
                        native_tray::set_locale(owner.read(cx).settings_menu_locale);
                    }
                    window.on_window_should_close(cx, move |window, cx| {
                        #[cfg(windows)]
                        let hide = native_tray::request_hide_on_close();
                        #[cfg(not(windows))]
                        let hide = false;
                        if let Some(owner) = owner.upgrade() {
                            return owner.update(cx, |view, cx| {
                                view.persist_session();
                                view.save_mixed_pane_layout(cx);
                                if hide {
                                    false
                                } else {
                                    view.request_runtime_quit(window, cx)
                                }
                            });
                        }
                        !hide
                    });
                }) {
                    eprintln!("Alera Native: could not bind tray lifecycle: {error}");
                }
                cx.on_app_quit(|_| {
                    native_tray::shutdown();
                    async {}
                })
                .detach();
            }
            #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
            if let Some(fixture) = smoke_fixture {
                _handle
                    .update(cx, |_, window, _| window.resize(size(px(1200.), px(800.))))
                    .expect("resize isolated Graph smoke window");
                cx.spawn(async move |cx| {
                    let mut scenario = native_git_graph_workbench_smoke::Scenario::new();
                    #[cfg(windows)]
                    let mut preview_scenario = native_document_preview_ui::PreviewSmoke::new();
                    let label = if native_preview_smoke {
                        "WORKBENCH_NATIVE_PREVIEW_SMOKE"
                    } else {
                        "WORKBENCH_GRAPH_SMOKE"
                    };
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(80))
                            .await;
                        match _handle.update(cx, |_, window, cx| {
                            native_components::clear_review_probes();
                            native_git_graph_workbench_smoke::clear_sidebar_badges();
                            native_git_graph_workbench_smoke::clear_legacy_preview_rows();
                            window.draw(cx).clear(cx);
                            #[cfg(windows)]
                            if native_preview_smoke {
                                return preview_scenario.tick(&fixture.root, &_view, window, cx);
                            }
                            scenario.tick(&fixture, &_view, window, cx)
                        }) {
                            Ok(Ok(true)) => {
                                println!("{label} PASS");
                                smoke_result.store(0, std::sync::atomic::Ordering::Release);
                                break;
                            }
                            Ok(Ok(false)) => {}
                            Ok(Err(error)) => {
                                eprintln!("{label} FAIL: {error}");
                                break;
                            }
                            Err(error) => {
                                eprintln!("{label} window error: {error}");
                                break;
                            }
                        }
                    }
                    let _ = cx.update(|cx| cx.quit());
                })
                .detach();
            }
            if !graph_smoke
                || matches!(
                    std::env::var("ALERA_GPUI_GRAPH_SMOKE_SUITE").as_deref(),
                    Ok("ghostty-legacy-preview" | "ghostty-ime")
                )
            {
                cx.activate(true);
            }
        });
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    if graph_smoke {
        drop(graph_fixture);
        std::process::exit(smoke_exit.load(std::sync::atomic::Ordering::Acquire));
    }
}

/// What the state of a window begins with.
struct WorkbenchStart {
    /// Restores and starts nothing, as for tests and for a look at another worktree.
    quiet: bool,
    model: WorkbenchModel,
    session_store: Option<PreviewSessionStore>,
    runtime_bridge: Option<RuntimeCliBridge>,
    recent_workspaces: Vec<PathBuf>,
    saved_projects: Vec<PathBuf>,
    native_settings_store: Option<NativeSettingsStore>,
    native_settings: NativeSettings,
    native_settings_error: Option<String>,
    initial_review_url: Option<String>,
    initial_visibility: ExplorerVisibilityOptions,
    initial_native_scrollback_lines: usize,
    terminal_engine_ui: native_terminal_engine_ui::TerminalEngineUi,
    initial_terminal_backend: alera_gpui_desktop::ghostty_backend_policy::GhosttyBackendPolicy,
    open_initial_terminal: bool,
    startup_started: Instant,
}

fn workbench_state(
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
        view.settings_menu_last_query = query.clone();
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
        agent_context_selection: None,
        agent_context_expanded: HashSet::new(),
        agent_context_pending: HashSet::new(),
        agent_context_feedback: None,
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
        account_mobile_ui: native_account_mobile_ui::AccountMobileUi::new(cx),
        peer_access_ui: native_peer_access_ui::PeerAccessUi::new(cx),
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
    workbench
}
