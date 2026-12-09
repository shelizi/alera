//! UI-agnostic workbench state and native desktop application services.
//! Tests can build this library without the heavyweight GPUI renderer.
rust_i18n::i18n!("locales", fallback = "en");

pub mod agent_navigation_queue;
pub mod ai_assist_model_discovery;
pub mod agent_profiles;
pub mod agent_quota;
mod agent_runtime_bridge;
pub mod agent_status_notifications;
pub mod agent_status_visual;
pub mod agent_windows_notifications;
pub mod ai_commit_bridge;
pub mod text_action_bridge;
pub mod edition;
pub mod native_updates;
pub mod pull_request_monitor;
pub mod mobile_pairing;
pub mod skill_install;
pub mod github_star;
pub mod editor;
pub mod editor_search;
pub mod editor_session;
pub mod editor_syntax_theme;
pub mod editor_tabs;
pub mod editor_text_runs;
pub mod explorer_drag;
pub mod explorer_git_badges;
pub mod explorer_ops;
pub mod explorer_selection;
pub mod explorer_visibility;
pub mod file_search;
pub mod git_actions;
pub mod git_stash_review;
pub mod git_branch_compare;
pub mod git_committed_preview_cache;
pub mod git_committed_preview_queue;
pub mod git_comparison_discovery;
pub mod git_compare_tabs;
pub mod git_conflict_compare;
pub mod git_external_open;
pub mod git_file_interop;
pub mod git_file_revision_compare;
pub mod git_file_split_diff;
pub mod git_compare_search;
pub mod git_graph_layout;
pub mod git_graph_render;
pub mod git_graph_search;
pub mod git_history;
pub mod git_ignore;
pub mod git_inspect;
pub mod git_original_tabs;
pub mod git_sidebar_layout;
pub mod git_watch;
pub mod history_sync_bridge;
pub mod host_tab_pins;
pub mod local_agent_detection;
pub mod managed_choice_discovery;
pub mod mcp_ui_bridge;
pub mod mcp_workspace_creation;
pub mod model;
#[cfg(windows)]
pub mod native_file_clipboard;
pub mod native_i18n;
pub mod native_language_server;
pub mod native_language_worker;
pub mod native_classic_language_import;
pub mod native_language_discovery;
pub mod native_language_npm;
pub mod native_language_watch;
pub mod native_language_providers;
pub mod native_modal;
pub mod native_settings;
pub mod native_shortcut_catalog;
pub mod shared_keyboard;
pub mod command_palette;
#[cfg(windows)]
pub mod native_toast_activation;
pub mod project_search;
pub mod workspace_replace;
pub mod project_settings_preview;
pub mod project_tree;
pub mod detached_editor_tab;
pub mod detached_host_tab;
pub mod detached_viewport;
mod external_terminal;
pub mod runtime_bridge;
pub mod runtime_catalog;
pub mod session;
pub mod settings_menu_catalog;
pub mod sidebar_manual_order;
pub mod syntax_highlighting;
pub mod terminal;
pub mod terminal_bootstrap;
pub mod terminal_output_budget;
pub mod terminal_panes;
pub mod terminal_stream_bridge;
pub mod terminal_osc52;
pub mod terminal_theme;
pub mod visible_line_hit;
pub mod visual_tokens;
pub mod vt_screen;
#[cfg(feature = "ghostty-vt-experiment")]
mod ghostty_backend_policy;
#[cfg(feature = "ghostty-vt-experiment")]
pub mod ghostty_vt;
#[cfg(feature = "ghostty-vt-experiment")]
pub mod ghostty_projection;
#[cfg(feature = "ghostty-vt-experiment")]
pub mod ghostty_search_compat;
#[cfg(feature = "ghostty-vt-experiment")]
pub mod ghostty_stream_mirror;
pub mod workbench_layout_store;
pub mod workbench_panes;
pub mod workbench_tabs;
pub mod workspace_sidebar_order;
pub mod workspace_tree;
pub mod worktree_content_search;
pub mod worktree_manager;

#[cfg(test)]
mod editor_safety;
