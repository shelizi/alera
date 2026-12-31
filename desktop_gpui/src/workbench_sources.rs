//! The source of the Workbench, for tests that look for code in it.

/// `main.rs` and every file split out of it, joined in one text.
pub(crate) const WORKBENCH_SOURCE: &str = concat!(
    include_str!("main.rs"),
    include_str!("native_workbench_view.rs"),
    include_str!("native_workbench_state.rs"),
    include_str!("native_mcp_requests_ui.rs"),
    include_str!("native_terminal_pointer_ui.rs"),
    include_str!("native_terminal_selection_ui.rs"),
    include_str!("native_terminal_keys_ui.rs"),
    include_str!("native_terminal_resize_ui.rs"),
    include_str!("native_git_graph_history.rs"),
    include_str!("native_git_compared_files_ui.rs"),
    include_str!("native_git_actions_ui.rs"),
    include_str!("native_git_commit_message_ui.rs"),
    include_str!("native_git_changes_selection_ui.rs"),
    include_str!("native_git_refresh.rs"),
    include_str!("native_git_original_tabs_ui.rs"),
    include_str!("native_explorer_open_ui.rs"),
    include_str!("native_explorer_actions_ui.rs"),
    include_str!("native_content_search_ui.rs"),
    include_str!("native_text_references_ui.rs"),
    include_str!("native_pane_layout_restore.rs"),
    include_str!("native_mixed_tabs_ui.rs"),
    include_str!("native_mixed_tab_actions_ui.rs"),
    include_str!("native_editor_panes_ui.rs"),
    include_str!("native_editor_files_ui.rs"),
);
