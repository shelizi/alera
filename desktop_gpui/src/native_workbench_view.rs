use super::*;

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
        let right_sidebar = self.render_right_sidebar(context_width, context_expanded, cx);

        div()
            .size_full()
            .key_context("AleraGpuiWorkbench")
            .relative()
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                if this.native_context_menu_open || this.native_popup_menu_open {
                    this.native_context_menu_open = false;
                    this.native_context_menus.clear();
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
            .on_action(cx.listener(Self::ask_editor_ai))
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
                    .child(right_sidebar)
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
                        } else if self.no_project_open() && self.workspace_cover().is_none() {
                            self.render_no_project(cx).into_any_element()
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
