//! Experimental Alera desktop shell powered by native GPUI without Flutter.
mod editor_ui;
mod native_action_dialog_ui;
mod native_agent_context_ui;
mod native_agent_quota_ui;
mod native_branch_picker_ui;
mod native_branch_range_ui;
mod native_compared_file_ui;
mod native_components;
mod native_content_search_ui;
mod native_diagram_preview_ui;
mod native_editor_assist;
mod native_editor_files_ui;
mod native_editor_host_ui;
mod native_editor_panes_ui;
mod native_explorer_files_ui;
mod native_explorer_list_ui;
mod native_explorer_menu_ui;
mod native_explorer_open_ui;
mod native_explorer_tooltip;
mod native_file_icons;
mod native_git_actions_ui;
mod native_git_changes_selection_ui;
mod native_git_changes_ui;
mod native_git_commit_form_ui;
mod native_git_commit_message_ui;
mod native_git_commit_ops_ui;
mod native_git_compare_find_ui;
mod native_git_compare_viewport;
mod native_git_compared_files_ui;
mod native_git_conflict_ui;
mod native_git_favorites_ui;
mod native_git_file_compare_ui;
mod native_git_graph_center_ui;
mod native_git_graph_compare_ui;
mod native_git_graph_history;
mod native_git_graph_menu_ui;
mod native_git_graph_operations_ui;
mod native_source_branch_ui;
mod native_git_graph_rows_ui;
mod native_git_graph_sidebar_ui;
#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
mod native_git_graph_workbench_smoke;
mod native_git_history_sidebar;
mod native_git_original_tabs_ui;
mod native_git_ref_menu_ui;
mod native_git_refresh;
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
use native_mixed_tabs_ui::{MixedTabDrag, TerminalTabDrag, TerminalTabDragPreview};
use native_mixed_tab_actions_ui::MixedContextAction;
use native_explorer_actions_ui::{ExplorerAction, ExplorerContextMenu, ExplorerMenuAction};
use native_git_changes_selection_ui::GitChangeMenuAction;
use native_git_actions_ui::{GitSourceControlMenuAction, GitUiAction};
use native_workbench_state::{WorkbenchStart, workbench_state};
mod dashboard_lane_ui;
#[path = "../../rust/src/api/keep_alive.rs"]
mod keep_alive_backend;
mod native_account_devices_ui;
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
mod native_explorer_actions_ui;
mod native_external_editor_ui;
mod native_external_terminal_ui;
mod native_git_graph_ui;
mod native_global_agents_ui;
mod native_history_sync_ui;
mod native_host_pins_ui;
mod native_host_terminal_create;
mod native_host_terminal_sessions;
mod native_host_title_ui;
#[path = "native_scratch_title_ui.rs"]
mod native_scratch_title_ui;
mod native_keep_alive_ui;
mod native_keyboard_settings_ui;
mod native_lead_settings_ui;
mod native_local_dictation_ui;
mod native_management_agent_ui;
mod native_mcp_editor_ui;
mod native_mcp_requests_ui;
mod native_microphone;
mod native_mixed_tab_actions_ui;
mod native_mixed_tabs_ui;
mod native_pane_layout_restore;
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
mod native_right_sidebar;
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
mod native_terminal_keys_ui;
mod native_terminal_links_ui;
mod native_terminal_model_ui;
mod native_terminal_paste_ui;
mod native_terminal_pointer_ui;
mod native_terminal_polling;
mod native_terminal_resize_ui;
mod native_terminal_selection_ui;
mod native_terminal_session_state_ui;
mod native_terminal_stream_pump;
mod native_terminal_tab_strip_ui;
mod native_terminal_toolbar_ui;
mod native_terminal_tools_ui;
mod native_text_action_settings_ui;
mod native_text_references;
mod native_text_references_ui;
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
mod native_workbench_state;
mod native_workbench_terminal_render;
mod native_workbench_view;
mod workbench_idle_timers;
#[cfg(test)]
mod workbench_sources;
mod native_workbench_window_setup;
mod native_workspace_directory_ui;
mod native_workspace_leaving_ui;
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
    source_branches: native_source_branch_ui::SourceBranches,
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
    git_history_background_loading: bool,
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
    /// Track every active GPUI Kit context menu until its DismissEvent.
    native_context_menu_open: bool,
    native_context_menus: HashSet<gpui::EntityId>,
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
    right_sidebar: Entity<native_right_sidebar::RightSidebar>,
    /// Shows nothing. Its notification redraws the Workbench without telling
    /// the observers of the Workbench.
    terminal_redraw: Entity<gpui::EmptyView>,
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
    account_devices_ui: native_account_devices_ui::AccountDevicesUi,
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
    fn open_global_agent_history_action(
        &mut self,
        _: &OpenGlobalAgentHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_global_agent_history(window, cx);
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
        self.load_source_branches(project_root.clone(), cx);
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
            WorkspaceBranch::New { source: self.source_branches.chosen(cx) }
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

    fn change_native_setting(
        &mut self,
        path: &str,
        value: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        self.change_shared_desktop_setting(path, value, cx);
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
        .unwrap_or_else(|| {
            let root = model.root();
            let no_project = session_store
                .as_ref()
                .is_some_and(|store| store.is_no_project_folder(root));
            if no_project { Vec::new() } else { vec![root.to_path_buf()] }
        });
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
                                view.native_context_menus.clear();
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
                    view.start_account_devices_watch(window, cx);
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
