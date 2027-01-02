//! Expanded Projects sidebar composition for the native workbench.
use super::*;

impl Workbench {
    pub(super) fn render_projects_sidebar(
        &self,
        projects_width: f32,
        workspace_root: PathBuf,
        show_agent_task_summaries: bool,
        agent_inventory_current: bool,
        active_sidebar_session: Option<(String, String, String)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.settings_menu_locale;
        let agent_ui_locale = self.settings_menu_locale;
        let show_recent_workspaces = self.show_recent_workspaces;
        let sidebar_search_input = self.sidebar_search_input.clone();
        let sidebar_search_query = self.sidebar_search_input.read(cx).query().trim().to_owned();
        let sidebar_search_active = !sidebar_search_query.is_empty();
        let recent_workspaces: Vec<_> = self
            .recent_workspaces
            .iter()
            .take(12)
            .cloned()
            .enumerate()
            .collect();
        let saved_projects: Vec<_> = self.saved_projects.iter().cloned().enumerate().collect();
        let empty_worktree_collapses = HashSet::new();
        let active_sidebar_workspaces: HashSet<_> = self.terminals.sessions.iter()
            .filter(|session| session.running && !self.terminals.session_list_is_stale())
            .map(|session| session.workspace_id.as_str())
            .collect();
        // Like Classic, a terminal keeps its workspace listed even after its
        // process ended. Before the first inventory nothing is folded.
        let sidebar_terminals_known = self.terminals.session_list_is_loaded();
        let sidebar_terminal_workspaces: HashSet<_> = self.terminals.sessions.iter()
            .map(|session| session.workspace_id.as_str())
            .chain(self.host_pin_snapshots.values()
                .filter(|tab| tab.terminal_session_id.is_some())
                .map(|tab| tab.workspace_id.as_str()))
            .collect();
        let sidebar_filters = &self.sidebar_view_options;
        let sidebar_filtered = sidebar_filters.is_filtered();
        let sidebar_sort_active = self.sidebar_order_prefs.as_ref().is_some_and(|prefs|
            prefs.project_sort != "name" || prefs.workspace_sort != "name");
        let sidebar_sort = if self.sidebar_order_prefs.as_ref().is_some_and(|prefs|
            [&prefs.project_sort, &prefs.workspace_sort].iter().any(|mode|
                matches!(mode.as_str(), "recent" | "activity"))) {
            SidebarSortContext::new(
                self.runtime_catalog.as_deref(), self.sidebar_order_prefs.as_ref(),
                &self.terminals.sessions, !self.terminals.session_list_is_stale(),
                chrono::Utc::now().timestamp_millis(),
            )
        } else {
            SidebarSortContext::default()
        };
        let sidebar_git_project = self.project_tree_groups.iter()
            .find(|group| group.is_active && !group.worktrees.is_empty())
            .map(|group| group.root.clone());
        let sidebar_has_git_projects = self.project_tree_groups.iter()
            .any(|group| !group.worktrees.is_empty());
        // Clone only the Arc, not the catalog's strings, vectors and maps.
        // The frame and its callbacks observe one consistent generation.
        let runtime_catalog = self.runtime_catalog.clone();
        let sidebar_catalog_index = SidebarCatalogIndex::new(runtime_catalog.as_deref());
        let sidebar_search = SidebarSearch::new(&sidebar_search_query, &sidebar_catalog_index);
        let mut project_tree_rows: Vec<_> = self
            .project_tree_groups
            .iter()
            .enumerate()
            .filter(|(_, group)| {
                sidebar_filters.project_roots.is_empty() || sidebar_filters.project_roots.contains(&group.root)
            })
            .filter_map(|(index, group)| {
                let catalog = runtime_catalog.as_deref();
                let show_all = !sidebar_search_active
                    || sidebar_search.project_matches(group);
                let mut entries = sidebar_workspaces_for_group(group, catalog);
                entries.retain(|entry| {
                    let has_terminal = sidebar_catalog_index.workspaces_at(&entry.path).iter()
                        .any(|workspace| active_sidebar_workspaces.contains(workspace.id.as_str()));
                    sidebar_filters.includes_worktree(entry, &sidebar_catalog_index, has_terminal)
                        && (show_all || sidebar_search.worktree_matches(entry))
                });
                if entries.is_empty() && (sidebar_filtered || !show_all) {
                    return None;
                }
                let order = self.sidebar_order_prefs.as_ref();
                let rows = order_worktree_rows_indexed(
                    &entries, &sidebar_catalog_index, order.map_or("name", |prefs| prefs.workspace_sort.as_str()),
                    order.filter(|prefs| prefs.workspace_is_manual())
                        .map(|prefs| prefs.workspace_order.as_slice()),
                    &sidebar_sort,
                );
                // Searching temporarily expands matching descendants without
                // modifying the user's persisted collapse preference.
                let collapsed =
                    !sidebar_search_active && self.collapsed_project_roots.contains(&group.root);
                Some((index, group.clone(), collapsed, rows))
            })
            .collect();
        project_tree_rows.sort_by_cached_key(|(_, group, _, rows)| {
            sidebar_sort.project_key(group, rows.iter().map(|row| row.entry.path.as_path()),
                runtime_catalog.as_deref(), self.sidebar_order_prefs.as_ref())
        });
        // The virtualized view no longer truncates the loaded project groups.

        let sidebar_all_projects_collapsed = !project_tree_rows.is_empty()
            && project_tree_rows.iter().all(|(_, _, collapsed, _)| *collapsed);
        let sidebar_search_empty = (sidebar_search_active || sidebar_filtered) && project_tree_rows.is_empty();
        let sidebar_collapse_roots: Vec<_> = project_tree_rows.iter().map(|(_, group, _, _)| group.root.clone()).collect();
        let project_tree_loading = self.project_tree_loading;
        let sidebar_order_prefs = self.sidebar_order_prefs.clone();
        let sidebar_reorder_hold = self.sidebar_reorder_hold.clone();
        let sidebar_reorder_hint = tr(
            self.settings_menu_locale,
            "Hold the handle for 0.5s to reorder",
        );
        let sidebar_drag_generation = self.workspace_generation;
        let visible_project_ids: Vec<String> = project_tree_rows
            .iter()
            .filter_map(|(_, group, _, _)| {
                sidebar_catalog_index.projects_at(&group.root).first()
                    .map(|project| project.id.clone())
            })
            .collect();
        let runtime_catalog_error = self.runtime_catalog_error.clone();
        let sidebar_menu_catalog = runtime_catalog.clone();
        let sidebar_rename_input = if self.sidebar_options_modal_open { None } else { self.sidebar_rename_input.clone() };
        let sidebar_create_input = if self.sidebar_options_modal_open { None } else { self.sidebar_create_input.clone() };
        let worktree_rows: Vec<_> = self
            .worktrees
            .iter()
            .take(24)
            .cloned()
            .enumerate()
            .collect();
        let worktree_error = self.worktree_error.clone();
        let worktree_loading = self.worktree_loading;
        let worktree_busy = self.worktree_busy;
        let worktree_create_input = self.worktree_create_input.clone();
        let worktree_create_root = self.worktree_create_root.clone();
        let worktree_create_from_existing = self.worktree_create_from_existing;
        let source_branches = self.render_source_branches(worktree_create_from_existing, cx);

        let show_agent_tab_titles = self.settings_extra_values
            .get("agents.showTabTitlesInSidebar")
            .and_then(serde_json::Value::as_bool) == Some(true);
        let registered_sidebar_workspaces: HashMap<&str, &PathBuf> = self
            .mcp_host_workspaces
            .iter()
            .map(|workspace| (workspace.id.as_str(), &workspace.path))
            .collect();
        let mut sidebar_agents_by_workspace: HashMap<
            PathBuf,
            Vec<native_sidebar_agent_icons::SidebarAgent>,
        > = HashMap::new();
        if !self.terminals.session_list_is_stale() {
            for session in &self.terminals.sessions {
                let agent_type = session.display_agent().unwrap_or("terminal");
                if !session.running {
                    continue;
                }
                let Some(path) = registered_sidebar_workspaces.get(session.workspace_id.as_str()) else {
                    continue;
                };
                sidebar_agents_by_workspace
                    .entry((*path).clone())
                    .or_default()
                    .push((
                        session.handle.clone(),
                        session.workspace_id.clone(),
                        session.tab_id.clone(),
                        agent_type.to_owned(),
                        AgentVisualState::for_session(session, agent_inventory_current),
                        native_global_agents_ui::dashboard_done_unread(session, &self.agent_completion_acknowledgements),
                        native_agent_context_ui::AgentTaskPresentation::from_context(
                            session.agent_type.as_ref().and(session.agent_context.as_ref()),
                        ),
                    ));
            }
            for agents in sidebar_agents_by_workspace.values_mut() {
                self.sort_sidebar_agents(agents);
            }
        }

        div()
            .id("projects-sidebar-expanded")
            .w(px(projects_width))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .when(self.projects_sidebar_collapsed, |panel| panel.hidden())
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(BORDER))
            .px_2()
            .gap_1()
            // Keep the compact Bots section above the independent Projects controls.
            .child(
                div()
                    .id("projects-brand-header")
                    .h(px(SECTION_HEADER_HEIGHT))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(gpui::img(classic_brand_logo()).w(px(16.0)).h(px(16.0)))
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("Alera")),
            )
            .child(self.render_projects_bots(cx))
            .child(
                div()
                    .id("projects-sidebar-search")
                    .child(sidebar_search_input),
            )
            .child(
                div()
                    .id("projects-sidebar-actions")
                    .h(px(38.0))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    // Classic's single Projects toolbar replaces separate
                    // Recent and Projects / Worktrees headings.
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_sm().child(tr(self.settings_menu_locale, "Projects")))
                    .child(div().flex_1())
                    .child(icon_button("projects-go-back", UiIcon::ChevronLeft,
                        tr(locale, "Go Back"), false)
                        .disabled(self.sidebar_back.is_empty())
                        .on_click(cx.listener(|view, _, _, cx| view.navigate_sidebar_history(false, cx))))
                    .child(icon_button("projects-go-forward", UiIcon::ChevronRight,
                        tr(locale, "Go Forward"), false)
                        .disabled(self.sidebar_forward.is_empty())
                        .on_click(cx.listener(|view, _, _, cx| view.navigate_sidebar_history(true, cx))))
                    .child(icon_button("projects-view-options", UiIcon::Sliders,
                        tr(locale, "View Options"), sidebar_filtered || sidebar_sort_active)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.open_sidebar_view_options(window, cx);
                        })))
                    .child(icon_button("projects-collapse-all",
                        if sidebar_all_projects_collapsed { UiIcon::ExpandAll } else { UiIcon::CollapseAll },
                        if sidebar_all_projects_collapsed { tr(locale, "Expand All") } else { tr(locale, "Collapse All") }, false)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            // Searching auto-expands without mutating the user's
                            // manual collapse state, matching Classic.
                            if !view.sidebar_search_input.read(cx).query().trim().is_empty() {
                                return;
                            }
                            for root in &sidebar_collapse_roots {
                                if sidebar_all_projects_collapsed {
                                    view.collapsed_project_roots.remove(root);
                                } else {
                                    view.collapsed_project_roots.insert(root.clone());
                                }
                            }
                            cx.notify();
                        })))
                    .child(icon_button("projects-new-workspace", UiIcon::Add,
                        if sidebar_has_git_projects { tr(locale, "New Workspace") } else { tr(locale, "Add a Git Project First") }, false)
                        .disabled(!sidebar_has_git_projects || self.worktree_busy)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.open_new_sidebar_workspace(sidebar_git_project.clone(), window, cx);
                        }))),
            )
            .child(
                div()
                    .id("project-tree-panel")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(if let Some(error) = runtime_catalog_error {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "Classic unavailable")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        native_components::compact_action("project-catalog-details", tr(locale, "Details"), true)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.model.set_status(format!(
                                                    "Classic catalog query failed: {error}"
                                                ));
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        icon_button(
                                            "project-catalog-inline-retry",
                                            UiIcon::Refresh,
                                            tr(locale, "Retry Classic catalog synchronization"),
                                            project_tree_loading,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.refresh_project_tree(cx);
                                        })),
                                    ),
                            )
                            .into_any_element()
                    } else {
                        div().h(px(0.0)).into_any_element()
                    })
                    .child(if let Some(input) = sidebar_rename_input {
                        div().flex().flex_col().gap_1().p_2()
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Rename Classic project / Workspace")))
                            .child(self.enter_submits(input, cx, |view, _, cx| view.submit_sidebar_rename(cx)))
                            .child(div().flex().gap_3()
                                .child(native_components::action_button("sidebar-rename-confirm", tr(locale, "Save display name"), true, false)
                                    .disabled(worktree_busy).loading(worktree_busy)
                                    .on_click(cx.listener(|this, _, _, cx| this.submit_sidebar_rename(cx))))
                                .child(native_components::compact_action("sidebar-rename-cancel", tr(locale, "Cancel"), !worktree_busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sidebar_rename_target = None;
                                        this.sidebar_rename_input = None;
                                        cx.notify();
                                    }))))
                            .into_any_element()
                    } else {
                        div().h(px(0.0)).into_any_element()
                    })
                    .child(if let Some(input) = sidebar_create_input {
                        div().flex().flex_col().gap_1().p_2()
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "New Classic tag / workspace section")))
                            .child(self.enter_submits(input, cx, |view, _, cx| view.submit_sidebar_create(cx)))
                            .child(div().flex().gap_3()
                                .child(native_components::action_button("sidebar-create-confirm", tr(locale, "Create"), true, false)
                                    .disabled(worktree_busy).loading(worktree_busy)
                                    .on_click(cx.listener(|this, _, _, cx| this.submit_sidebar_create(cx))))
                                .child(native_components::compact_action("sidebar-create-cancel", tr(locale, "Cancel"), !worktree_busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sidebar_create_target = None;
                                        this.sidebar_create_input = None;
                                        cx.notify();
                                    }))))
                            .into_any_element()
                    } else {
                        div().h(px(0.0)).into_any_element()
                    })
                    .child(if sidebar_search_empty {
                        div()
                            .id("project-search-empty")
                            .px_2()
                            .py_3()
                            .text_sm()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, "No matching projects or worktrees"))
                            .into_any_element()
                    } else {
                        div().h(px(0.0)).into_any_element()
                    })
                    .child(
                        {
                            use alera_gpui_desktop::workspace_sidebar_order::{
                                append_sidebar_virtual_group, sidebar_agent_icons_per_line, sidebar_agent_indent,
                                sidebar_section_title, SidebarAgentLayout, SidebarVirtualKind,
                            };
                            use alera_gpui_desktop::workspace_sidebar_activity::{
                                fold_sidebar_rows, SidebarFoldedRows, SidebarRowState,
                            };
                            let mut virtual_rows = Vec::new();
                            let mut project_metadata_by_root = HashMap::new();
                            let mut workspace_metadata_by_path = HashMap::new();
                            let mut sidebar_agent_counts = HashMap::new();
                            let groups: Vec<_> = project_tree_rows.into_iter().enumerate()
                                .map(|(group_pos, (index, group, collapsed, rows))| {
                                    if let Some(project) = sidebar_catalog_index.projects_at(&group.root).first() {
                                        project_metadata_by_root.insert(group.root.clone(), (**project).clone());
                                    }
                                    let workspace_count = rows.len();
                                    let visible_worktree_ids: Vec<String> = rows.iter()
                                        .filter_map(|row| sidebar_catalog_index.workspaces_at(&row.entry.path).first()
                                            .map(|workspace| workspace.id.clone()))
                                        .collect();
                                    let folded = if collapsed {
                                        SidebarFoldedRows::default()
                                    } else {
                                        fold_sidebar_rows(rows, if sidebar_search_active {
                                            &empty_worktree_collapses
                                        } else {
                                            &self.collapsed_worktree_paths
                                        }, |fold| sidebar_search_active
                                            || self.expanded_sidebar_folds.contains(&(group.root.clone(), fold)),
                                        |row| {
                                            let registered = sidebar_catalog_index.workspaces_at(&row.entry.path);
                                            // Its progress or failure must stay in sight.
                                            if self.worktree_progress.contains_key(&row.entry.path) {
                                                SidebarRowState::Active
                                            } else if registered.first().is_some_and(|workspace| workspace.is_archived) {
                                                SidebarRowState::Archived
                                            } else if !sidebar_terminals_known
                                                || row.entry.is_primary
                                                || row.entry.path == workspace_root
                                                || registered.iter().any(|workspace| workspace.is_pinned
                                                    || sidebar_terminal_workspaces.contains(workspace.id.as_str()))
                                            {
                                                SidebarRowState::Active
                                            } else {
                                                SidebarRowState::Idle
                                            }
                                        })
                                    };
                                    let SidebarFoldedRows { rows: workspaces, headers: folds } = folded;
                                    if !collapsed {
                                        for (row, _) in &workspaces {
                                            if let Some(workspace) = sidebar_catalog_index.workspaces_at(&row.entry.path).first() {
                                                workspace_metadata_by_path.insert(row.entry.path.clone(), (**workspace).clone());
                                            }
                                            if let Some(agents) = sidebar_agents_by_workspace.get(&row.entry.path) {
                                                let mut counts = HashMap::new();
                                                for (_, _, _, kind, _, _, _) in agents {
                                                    *counts.entry(kind.clone()).or_insert(0usize) += 1;
                                                }
                                                sidebar_agent_counts.insert(row.entry.path.clone(), counts);
                                            }
                                        }
                                    }
                                    append_sidebar_virtual_group(
                                        &mut virtual_rows, group_pos, collapsed, group.error.is_some(),
                                        &workspaces, &folds, |row| SidebarAgentLayout {
                                            summaries: sidebar_agents_by_workspace.get(&row.entry.path).into_iter().flatten()
                                                .map(|(_, _, _, _, _, _, task)| task.has_inline_progress(show_agent_task_summaries))
                                                .collect(),
                                            icons_per_line: (!sidebar_filters.agents_as_list)
                                                .then(|| sidebar_agent_icons_per_line(projects_width, row.depth)),
                                            detailed_rows: sidebar_filters.agents_as_list
                                                || sidebar_filters.expanded_agents.contains(&row.entry.path),
                                        },
                                    );
                                    (index, group, collapsed, workspace_count, visible_worktree_ids, workspaces, folds)
                                }).collect();
                            let sizes = std::rc::Rc::new(virtual_rows.iter().map(|row| {
                                gpui::size(px(0.), px(row.height as f32))
                            }).collect::<Vec<_>>());
                            let workspace_root = workspace_root.clone();
                            gpui_kit::base::v_virtual_list(
                                cx.entity(), "project-tree-scroll", sizes,
                                move |this, range, _, cx| {
                                    range.map(|row_index| {
                                        let virtual_row = virtual_rows[row_index];
                                        let height = virtual_row.height as f32;
                                        match virtual_row.kind {
                                            SidebarVirtualKind::Project { group: group_pos } => {
                                                let (index, group, collapsed, workspace_count, _, _, _) = &groups[group_pos];
                                                let index = *index;
                                                let fold_root = group.root.clone();
                                                let current = group.is_active;
                                                let project_metadata = project_metadata_by_root.get(&group.root);
                                                let menu_project_id = project_metadata.map(|project| project.id.clone());
                                                let project_room_id = menu_project_id.clone();
                                                let project_context_root = group.root.clone();

                                                let git_project = !group.worktrees.is_empty();
                                                let title = project_metadata.map(|project| project.name.clone())
                                                    .unwrap_or_else(|| group.label.clone());
                                                let project_drag_id = menu_project_id.clone().unwrap_or_default();
                                                let project_drop_id = menu_project_id.clone();
                                                let project_drop_visible_ids = visible_project_ids.clone();
                                                let project_drag_caption = title.clone();
                                                let project_hold_key = format!("project:{project_drag_id}");
                                                let project_press_key = project_hold_key.clone();
                                                let project_preview_key = project_hold_key.clone();
                                                let project_press_gate = sidebar_reorder_hold.clone();
                                                let project_preview_gate = sidebar_reorder_hold.clone();
                                                let project_drag_gate = sidebar_reorder_hold.clone();
                                                let project_hint = sidebar_reorder_hint.clone();
                                                let project_preview_hint = sidebar_reorder_hint.clone();
                                                let can_reorder_project = menu_project_id.is_some() && !sidebar_search_active && !sidebar_filtered
                                                    && sidebar_order_prefs.as_ref()
                                                        .is_some_and(|prefs| prefs.project_is_manual());
                                                let project_workspace_count = *workspace_count;
                                                let project_create_root = group.root.clone();
                                                div()
                                                .id(gpui::SharedString::from(format!("project-context-header:{}", group.root.display())))
                                                .h(px(height)).w_full().min_w_0().py_1()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .cursor_pointer()
                                                .child(icon(UiIcon::Folder, 14.0, MUTED))
                                                .child(
                                                    gpui_kit::component::list::ListItem::new(("project-tree-open", index))
                                                        .flex_1().min_w_0().px_1().py_1().text_sm()
                                                        .cursor_pointer()
                                                        .selected(current)
                                                        .accessibility_label(title.clone())
                                                        .child(div().min_w_0().truncate()
                                                            .id(("project-room-drag", index))
                                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                                            .when_some(project_room_id, |row, project| {
                                                                let caption = title.clone();
                                                                row.on_drag(
                                                                    SidebarRoomDrag { project, agent: None, generation: sidebar_drag_generation },
                                                                    move |_, _, _, cx| cx.new(|_| TerminalTabDragPreview { label: caption.clone() }),
                                                                )
                                                            })
                                                            .child(title))
                                                        .on_drop(cx.listener(move |this, drag: &SidebarOrderDrag, _, cx| {
                                                            this.drop_sidebar_order(
                                                                drag, SidebarOrderKind::Project, project_drop_id.clone(),
                                                                project_drop_visible_ids.clone(), cx,
                                                            );
                                                        })))
                                                .when(can_reorder_project, |row| row.child(
                                                    div()
                                                        .id(("project-reorder-grip", index))
                                                        .w(px(26.0)).h(px(28.0))
                                                        .flex().items_center().justify_center()
                                                        .rounded_md()
                                                        .hover(|style| style.bg(rgb(ELEVATED)))
                                                        .tooltip(move |window, cx| {
                                                            gpui_kit::component::tooltip::Tooltip::new(project_hint.clone()).build(window, cx)
                                                        })
                                                        .child(icon(UiIcon::GripVertical, 14.0, MUTED))
                                                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |_, _, _, _| {
                                                            if let Ok(mut gate) = project_press_gate.lock() {
                                                                gate.press(&project_press_key, Instant::now());
                                                            }
                                                        }))
                                                        .on_drag(
                                                            SidebarOrderDrag {
                                                                kind: SidebarOrderKind::Project,
                                                                id: project_drag_id,
                                                                generation: sidebar_drag_generation,
                                                                hold: project_drag_gate,
                                                            },
                                                            move |_, _, _, cx| {
                                                                let ready = project_preview_gate.lock()
                                                                    .map(|mut gate| gate.drag_started(&project_preview_key, Instant::now()))
                                                                    .unwrap_or(false);
                                                                let caption = if ready {
                                                                    format!("↕ {}", project_drag_caption)
                                                                } else {
                                                                    project_preview_hint.clone()
                                                                };
                                                                cx.new(|_| TerminalTabDragPreview { label: caption })
                                                            },
                                                        ),
                                                ))
                                                .when(group.is_saved, |header| header.child(icon(UiIcon::Pin, 12.0, MUTED)))
                                                .child(div().text_xs().text_color(rgb(MUTED)).child(project_workspace_count.to_string()))
                                                .child(icon(if *collapsed { UiIcon::ChevronDown } else { UiIcon::ChevronUp }, 14.0, MUTED))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if !sidebar_search_active && !this.collapsed_project_roots.remove(&fold_root) {
                                                        this.collapsed_project_roots.insert(fold_root.clone());
                                                    }
                                                    cx.notify();
                                                }))
                                                .when(git_project, |row| row.child(icon_button(("project-create-worktree", index), UiIcon::Add,
                                                    tr(locale, "New Workspace in This Project"), false)
                                                    .on_click(cx.listener(move |view, _, window, cx| {
                                                        cx.stop_propagation();
                                                        view.open_new_sidebar_workspace(Some(project_create_root.clone()), window, cx);
                                                    }))))
                                                .context_menu(Self::sidebar_project_context_menu(
                                                    cx.entity().downgrade(), project_context_root,
                                                    menu_project_id, current, git_project,
                                                )).into_any_element()
                                            }
                                            SidebarVirtualKind::Section { group, workspace } => {
                                                let (row, _) = &groups[group].5[workspace];
                                                div().w_full().min_w_0().h(px(height)).pl_3()
                                                    .flex().items_center().text_xs().text_color(rgb(MUTED))
                                                    .child(div().flex_1().min_w_0().truncate().child(sidebar_section_title(row).unwrap_or_default().to_owned()))
                                                    .into_any_element()
                                            }
                                            SidebarVirtualKind::Fold { group: group_pos, header } => {
                                                let (index, group, _, _, _, _, folds) = &groups[group_pos];
                                                this.render_sidebar_fold_header(
                                                    *index, &group.root, folds[header], height, sidebar_search_active, cx,
                                                )
                                            }
                                            SidebarVirtualKind::Workspace { group: group_pos, workspace: child_index } => {
                                                let (index, group, _, _, visible_worktree_ids, workspaces, _) = &groups[group_pos];
                                                let index = *index;
                                                let (row, has_children) = &workspaces[child_index];
                                                let entry = row.entry.clone();

                                                let depth = row.depth;
                                                let is_primary_workspace = entry.is_primary;
                                                let target = entry.path.clone();
                                                let sidebar_agents = sidebar_agents_by_workspace
                                                    .get(&target).map(Vec::as_slice).unwrap_or_default();
                                                // One nobody has heard of must not hide what another does.
                                                let mut agent_states = sidebar_agents.iter()
                                                    .filter_map(|(_, _, _, _, state, _, _)| *state);
                                                let first_agent_state = agent_states.clone().next();
                                                let workspace_agent_state = agent_states
                                                    .find(|state| *state != AgentVisualState::Unknown)
                                                    .or(first_agent_state);
                                                let workspace_done_unread = sidebar_agents.iter().any(|(_, _, _, _, _, unread, _)| *unread);

                                                let active = workspace_root == target;
                                                let menu_root = group.root.clone();
                                                let menu_path = target.clone();
                                                let fold_path = target.clone();
                                                let children_collapsed = !sidebar_search_active
                                                    && this.collapsed_worktree_paths.contains(&target);
                                                let menu_catalog = sidebar_menu_catalog.clone();
                                                let metadata = workspace_metadata_by_path.get(&target);
                                                let workspace_drop_id = metadata.map(|workspace| workspace.id.clone());
                                                let workspace_drag_id = workspace_drop_id.clone().unwrap_or_default();
                                                let workspace_room_place = metadata.map(|workspace|
                                                    (workspace.project_id.clone(), workspace.id.clone()));
                                                let workspace_drop_visible = visible_worktree_ids.clone();
                                                let workspace_pinned = metadata.is_some_and(|workspace| workspace.is_pinned);
                                                let workspace_archived = metadata.is_some_and(|workspace| workspace.is_archived);
                                                let progress = this.render_worktree_progress(&target, agent_ui_locale);
                                                let pr_badge = (!workspace_archived && progress.is_none()).then(|| this.render_workspace_pull_request_badge(&target, entry.branch.as_deref())).flatten();
                                                let label = metadata.map(|workspace| workspace.name.clone())
                                                    .unwrap_or_else(|| entry.branch.unwrap_or_else(|| {
                                                        if entry.detached { "Detached HEAD".into() } else { tr(agent_ui_locale, "Unnamed") }
                                                    }));
                                                let workspace_drag_caption = label.clone();
                                                let workspace_hold_key = format!("workspace:{workspace_drag_id}");
                                                let workspace_press_key = workspace_hold_key.clone();
                                                let workspace_preview_key = workspace_hold_key.clone();
                                                let workspace_press_gate = sidebar_reorder_hold.clone();
                                                let workspace_preview_gate = sidebar_reorder_hold.clone();
                                                let workspace_drag_gate = sidebar_reorder_hold.clone();
                                                let workspace_hint = sidebar_reorder_hint.clone();
                                                let workspace_preview_hint = sidebar_reorder_hint.clone();
                                                let can_reorder_workspace = metadata.is_some() && !sidebar_search_active && !sidebar_filtered
                                                    && sidebar_order_prefs.as_ref()
                                                        .is_some_and(|prefs| prefs.workspace_is_manual());
                                                div()
                                                .id(gpui::SharedString::from(format!("project-worktree-header:{}", target.display())))
                                                .w_full().min_w_0().h(px(height))
                                                .flex().items_center()
                                                .child(gpui_kit::component::list::ListItem::new(("project-tree-worktree", index * 128 + child_index))
                                                .flex_1().min_w_0()
                                                .pl(px(10.0 + depth.min(8) as f32 * 12.0))
                                                .pr_1().py_0().h(px(height))
                                                .selected(active)
                                                .accessibility_label(format!("{} · {}", label, target.display()))
                                                .cursor_pointer()
                                                .text_sm()
                                                .text_color(rgb(if active && !workspace_archived { TEXT } else { MUTED }))
                                                .child(
                                                    div().min_w_0().w_full().flex().items_center().gap_2()
                                                        .child(
                                                            div().w(px(12.0)).h(px(12.0)).flex_shrink_0()
                                                                .flex().items_center().justify_center()
                                                                .child(if workspace_done_unread && matches!(workspace_agent_state, Some(AgentVisualState::Done)) {
                                                                    div().w(px(10.0)).h(px(10.0)).rounded_full().bg(rgb(AGENT_WAITING)).into_any_element()
                                                                } else if let Some(state) = workspace_agent_state {
                                                                    native_agent_quota_ui::agent_run_indicator(state, 10.0)
                                                                } else {
                                                                    div().w(px(8.0)).h(px(8.0)).rounded_full()
                                                                        .bg(rgb(if active { AGENT_DONE } else { MUTED }))
                                                                        .into_any_element()
                                                                }),
                                                        )
                                                        .child(div().flex_1().min_w_0().truncate()
                                                            .id(("worktree-path-drag", index * 128 + child_index))
                                                            .font_weight(if active { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                                                            .on_drag(
                                                                SidebarPathDrag {
                                                                    path: target.clone(), place: workspace_room_place,
                                                                    generation: sidebar_drag_generation,
                                                                },
                                                                {
                                                                    let caption = label.clone();
                                                                    move |_, _, _, cx| cx.new(|_| TerminalTabDragPreview { label: caption.clone() })
                                                                },
                                                            )
                                                            .child(label))
                                                        .children(pr_badge)
                                                        .children(progress)
                                                        .when(workspace_pinned, |row| row.child(icon(UiIcon::Pin, 12.0, MUTED)))
                                                        .child(icon(if is_primary_workspace { UiIcon::Folder } else { UiIcon::Branch }, 12.0, MUTED)),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.switch_workspace(target.clone(), cx);
                                                }))
                                                .on_drop(cx.listener(move |this, drag: &SidebarOrderDrag, _, cx| {
                                                    this.drop_sidebar_order(
                                                        drag, SidebarOrderKind::Workspace, workspace_drop_id.clone(),
                                                        workspace_drop_visible.clone(), cx,
                                                    );
                                                })))
                                                .when(*has_children && !sidebar_search_active, |row| row.child(
                                                    icon_button(("workspace-toggle-children", index * 128 + child_index),
                                                        if children_collapsed { UiIcon::ChevronRight } else { UiIcon::ChevronDown },
                                                        tr(locale, "Expand or Collapse Child Worktrees"), false)
                                                        .on_click(cx.listener(move |view, _, _, cx| {
                                                            if !view.collapsed_worktree_paths.remove(&fold_path) {
                                                                view.collapsed_worktree_paths.insert(fold_path.clone());
                                                            }
                                                            cx.notify();
                                                        })),
                                                ))
                                                .when(can_reorder_workspace, |row| row.child(
                                                    div()
                                                        .id(("workspace-reorder-grip", index * 128 + child_index))
                                                        .w(px(26.0)).h(px(27.0))
                                                        .flex().items_center().justify_center()
                                                        .rounded_md()
                                                        .hover(|style| style.bg(rgb(ELEVATED)))
                                                        .tooltip(move |window, cx| {
                                                            gpui_kit::component::tooltip::Tooltip::new(workspace_hint.clone()).build(window, cx)
                                                        })
                                                        .child(icon(UiIcon::GripVertical, 14.0, MUTED))
                                                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |_, _, _, _| {
                                                            if let Ok(mut gate) = workspace_press_gate.lock() {
                                                                gate.press(&workspace_press_key, Instant::now());
                                                            }
                                                        }))
                                                        .on_drag(
                                                            SidebarOrderDrag {
                                                                kind: SidebarOrderKind::Workspace,
                                                                id: workspace_drag_id,
                                                                generation: sidebar_drag_generation,
                                                                hold: workspace_drag_gate,
                                                            },
                                                            move |_, _, _, cx| {
                                                                let ready = workspace_preview_gate.lock()
                                                                    .map(|mut gate| gate.drag_started(&workspace_preview_key, Instant::now()))
                                                                    .unwrap_or(false);
                                                                let caption = if ready {
                                                                    format!("↕ {}", workspace_drag_caption)
                                                                } else {
                                                                    workspace_preview_hint.clone()
                                                                };
                                                                cx.new(|_| TerminalTabDragPreview { label: caption })
                                                            },
                                                        ),
                                                ))
                                                .context_menu(Self::sidebar_workspace_context_menu(
                                                    cx.entity().downgrade(), menu_root, menu_path,
                                                    metadata.cloned(), menu_catalog,
                                                    is_primary_workspace,
                                                )).into_any_element()
                                            }
                                            SidebarVirtualKind::AgentIcons { group: group_pos, workspace, start, end } => {
                                                let (index, _, _, _, _, workspaces, _) = &groups[group_pos];
                                                let (row, _) = &workspaces[workspace];
                                                this.render_sidebar_agent_icon_line(
                                                    *index, &row.entry.path, &sidebar_agents_by_workspace[&row.entry.path],
                                                    start..end, sidebar_agent_indent(row.depth), height,
                                                    active_sidebar_session.as_ref(), cx,
                                                )
                                            }
                                            SidebarVirtualKind::Agent { group: group_pos, workspace, agent } => {
                                                let (index, _, _, _, _, workspaces, _) = &groups[group_pos];
                                                let (row, _) = &workspaces[workspace];
                                                let depth = row.depth;
                                                let (handle, workspace_id, tab_id, agent_type, visual_state, done_unread, task) =
                                                    sidebar_agents_by_workspace[&row.entry.path][agent].clone();
                                                let provider_name = native_agent_quota_ui::sidebar_agent_display_name(&agent_type);
                                                let duplicate = sidebar_agent_counts.get(&row.entry.path).and_then(|counts| counts.get(&agent_type)).copied().unwrap_or(0) > 1;
                                                let agent_caption = if duplicate {
                                                    format!("{} · {}", provider_name, tab_id.chars().take(6).collect::<String>())
                                                } else {
                                                    provider_name.to_owned()
                                                };
                                                let host_title = this.host_pin_snapshots.get(&(workspace_id.clone(), tab_id.clone()))
                                                    .filter(|snapshot| snapshot.terminal_session_id.as_deref() == Some(handle.as_str()));
                                                let manual_title = host_title.is_some_and(|snapshot| snapshot.manual_title);
                                                let fallback_title = sidebar_agent_title(
                                                    host_title.and_then(|snapshot| snapshot.title.as_deref()),
                                                    manual_title, show_agent_tab_titles, &agent_caption,
                                                );
                                                let agent_caption = task.title(show_agent_task_summaries && !manual_title, fallback_title);
                                                let summary = task.inline_progress(show_agent_task_summaries);
                                                let agent_tooltip = if done_unread {
                                                    format!("{} · {}", provider_name, tr(agent_ui_locale, "Done (Unread)"))
                                                } else { visual_state.map(|state| state.tooltip(&agent_type, agent_ui_locale))
                                                    .unwrap_or_else(|| tr_message(agent_ui_locale, &format!("Open {provider_name}"))) };
                                                let mut agent_tooltip = task.tooltip(&agent_tooltip, agent_ui_locale);
                                                if let Some(status) = host_title.and_then(|snapshot| snapshot.title_generation.as_ref()).and_then(|generation| generation.status_label()) {
                                                    agent_tooltip.push_str(&format!("\n{}", tr(agent_ui_locale, status)));
                                                }
                                                let agent_project = workspace_metadata_by_path.get(&row.entry.path)
                                                    .map(|workspace| workspace.project_id.clone());
                                                let agent_title_menu = (handle.clone(), workspace_id.clone(), tab_id.clone());
                                                let has_title_menu = this.agent_title_snapshot(&handle, &workspace_id, &tab_id).is_some();
                                                let selected = active_sidebar_session.as_ref().is_some_and(|(h, w, t)|
                                                    h == &handle && w == &workspace_id && t == &tab_id);
                                                let closing = this.host_tab_closing.contains(&(handle.clone(), workspace_id.clone(), tab_id.clone()));
                                                let row = gpui_kit::component::list::ListItem::new(
                                                    format!("project-tree-session:{index}:{workspace_id}:{tab_id}:{handle}"))
                                                    .w_full().min_w_0().h(px(height))
                                                    .px_2().py_0()
                                                    .selected(selected)
                                                    .accessibility_label(agent_caption.clone())
                                                    .cursor_pointer()
                                                    .child(div().w_full().min_w_0().flex().items_center().gap_2()
                                                    .id("agent-room-drag")
                                                    .when_some(agent_project, |row, project| row.on_drag(
                                                        SidebarRoomDrag {
                                                            project,
                                                            agent: Some((workspace_id.clone(), tab_id.clone())),
                                                            generation: sidebar_drag_generation,
                                                        },
                                                        {
                                                            let caption = agent_caption.clone();
                                                            move |_, _, _, cx| cx.new(|_| TerminalTabDragPreview { label: caption.clone() })
                                                        },
                                                    ))
                                                    .child(
                                                        div().w(px(12.0)).h(px(12.0)).flex_shrink_0()
                                                            .flex().items_center().justify_center()
                                                            .child(if done_unread {
                                                                div().w(px(10.0)).h(px(10.0)).rounded_full().bg(rgb(AGENT_WAITING)).into_any_element()
                                                            } else if let Some(state) = visual_state {
                                                                native_agent_quota_ui::agent_run_indicator(state, 10.0)
                                                            } else {
                                                                div().w(px(7.0)).h(px(7.0)).rounded_full()
                                                                    .bg(rgb(MUTED)).into_any_element()
                                                            }),
                                                    )
                                                    .child(native_agent_quota_ui::sidebar_agent_identity_icon(&agent_type, selected))
                                                    .child(div().flex_1().min_w_0().flex().flex_col()
                                                        .child(div().truncate().text_xs()
                                                            .text_color(rgb(if selected { TEXT } else { MUTED })).child(agent_caption))
                                                        .when_some(summary, |row, text| row.child(
                                                            div().truncate().text_xs().text_color(rgb(MUTED)).child(text)
                                                        )))
                                                    .when(closing, |row| row.child(div().text_xs().text_color(rgb(MUTED)).child("..."))))
                                                    .on_click(cx.listener(move |view, _, _, cx| {
                                                        view.open_sidebar_agent_tab(
                                                            handle.clone(), workspace_id.clone(),
                                                            tab_id.clone(), cx,
                                                        );
                                                    }));
                                                let row = native_agent_context_ui::with_agent_tooltip(row, agent_tooltip);
                                                let row = if has_title_menu {
                                                    row.context_menu(Self::kit_sidebar_agent_title_menu(
                                                        cx.entity().downgrade(), agent_title_menu.0, agent_title_menu.1, agent_title_menu.2,
                                                    )).into_any_element()
                                                } else {
                                                    row.into_any_element()
                                                };
                                                div().w_full().min_w_0().h(px(height)).pl(px(sidebar_agent_indent(depth))).relative()
                                                    .child(row)
                                                    .when(selected, |line| line.child(
                                                        div().absolute().left(px(sidebar_agent_indent(depth))).top(px(4.0)).bottom(px(4.0))
                                                            .w(px(3.0)).rounded_full().bg(rgb(alera_gpui_desktop::visual_tokens::ACCENT))
                                                    ))
                                                    .into_any_element()
                                            }
                                            SidebarVirtualKind::Error { group } => {
                                                let error = format!("Git unavailable: {}", groups[group].1.error.as_deref().unwrap_or_default());
                                                div().id(("project-tree-error", group)).w_full().min_w_0().h(px(height))
                                                    .px_2().flex().items_center().text_xs().text_color(rgb(MUTED))
                                                    .child(div().min_w_0().truncate().child(tr_message(locale, &error)))
                                                    .tooltip(move |window, cx| {
                                                        native_agent_context_ui::build_agent_tooltip(error.clone(), window, cx)
                                                    }).into_any_element()
                                            }
                                        }
                                    }).collect::<Vec<_>>()
                                },
                            ).track_scroll(&self.sidebar_tree_scroll).flex_1().min_h_0().w_full()
                        }
                    ),
            )
            .child(
                div()
                    .id("project-management-details")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(!self.show_project_management, |panel| panel.hidden())
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_sm()
                            .child(tr(locale, "Saved projects")),
                    )
                    .child(div().flex().items_center().gap_1()
                        .child(icon_button("project-management-recent", UiIcon::History,
                            tr(locale, "Show recent workspaces"), show_recent_workspaces)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.show_recent_workspaces = !view.show_recent_workspaces;
                                cx.notify();
                            })))
                        .child(icon_button("project-pin-current", UiIcon::Check,
                            tr(locale, "Save / pin the current project"), false)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.pin_current_project(cx);
                            })))),
            )
            .child(
                div()
                    .id("saved-projects-scroll")
                    .max_h(px(72.0))
                    .overflow_y_scroll()
                    .children(saved_projects.into_iter().map(|(index, path)| {
                        let open_path = path.clone();
                        let unpin_path = path.clone();
                        let title = path.file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        let active = workspace_root == path;
                        div()
                            .id(("saved-project-row", index))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                gpui_kit::component::list::ListItem::new(("saved-project-open", index))
                                    .flex_1().min_w_0().h(px(28.0)).py_0().text_sm()
                                    .selected(active)
                                    .accessibility_label(path.display().to_string())
                                    .child(div().min_w_0().truncate().child(title))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.switch_workspace(open_path.clone(), cx);
                                    })),
                            )
                            .child(
                                sidebar_icon_button(("saved-project-unpin", index), UiIcon::Close, tr(locale, "Unpin project"), false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.unpin_project(&unpin_path, cx);
                                    })),
                            )
                    })),
            )
            .child(if show_recent_workspaces {
                div()
                    .id("project-workspaces-scroll")
                    .max_h(px(82.0))
                    .overflow_y_scroll()
                    .children(recent_workspaces.into_iter().map(|(index, path)| {
                        let active = workspace_root == path;
                        let title = path.file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        gpui_kit::component::list::ListItem::new(("project-workspace", index))
                            .w_full().min_w_0().px_1().py_1()
                            .selected(active)
                            .accessibility_label(path.display().to_string())
                            .child(div().w_full().min_w_0().flex().flex_col().gap_1()
                                .child(div().text_sm().truncate().child(title))
                                .child(div().text_xs().text_color(rgb(MUTED)).truncate().child(path.display().to_string())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.switch_workspace(path.clone(), cx);
                            }))
                    }))
                    .into_any_element()
            } else {
                div().h(px(0.0)).into_any_element()
            })
            .child(
                div()
                    .id("project-worktree-heading")
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(div().font_weight(gpui::FontWeight::BOLD).text_sm().child(tr(locale, "Git Worktrees")))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                sidebar_icon_button("worktree-refresh", UiIcon::Refresh, tr(locale, "Refresh worktrees"), false)
                                    .disabled(worktree_loading || worktree_busy).loading(worktree_loading)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_worktrees(cx);
                                    })),
                            )
                            .child(
                                native_components::choice_button("worktree-add-toggle", tr(locale, "+ New"), worktree_create_input.is_some(),
                                    !worktree_busy && !self.mcp_workspace_create_busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_worktree_creator(cx);
                                    })),
                            ),
                    ),
            )
            .child(if let Some(input) = worktree_create_input {
                div()
                    .id("worktree-create-form")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(rgb(MUTED))
                        .child(tr_message(locale, &format!("Project: {}", worktree_create_root.as_deref()
                            .unwrap_or(workspace_root.as_path()).display()))))
                    .when(!worktree_create_from_existing, |form| {
                        form.child(self.enter_submits(input, cx, |view, _, cx| view.create_worktree(cx)))
                    })
                    .child(
                        ButtonGroup::new("worktree-create-branch-mode").small().outline()
                            .disabled(worktree_busy || self.mcp_workspace_create_busy)
                            .child(Button::new("worktree-new-branch").label(tr(locale, "New branch")).selected(!worktree_create_from_existing))
                            .child(Button::new("worktree-existing-branch").label(tr(locale, "Existing branch")).selected(worktree_create_from_existing))
                            .on_click(cx.listener(|this, selected: &Vec<usize>, _, cx| {
                                if this.worktree_busy || this.mcp_workspace_create_busy { return; }
                                match selected.as_slice() {
                                    [0] => this.worktree_create_from_existing = false,
                                    [1] => this.worktree_create_from_existing = true,
                                    _ => return,
                                }
                                cx.notify();
                            }))
                    )
                    .child(source_branches)
                    .child(
                        native_components::action_button(
                            "worktree-create-confirm",
                            if worktree_create_from_existing { tr(locale, "Checkout existing branch into Worktree") } else { tr(locale, "Create branch + Worktree") },
                            true, false,
                        ).loading(worktree_busy).disabled(worktree_busy || self.mcp_workspace_create_busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.create_worktree(cx);
                            })),
                    )
                    .into_any_element()
            } else {
                div().h(px(0.0)).into_any_element()
            })
            .child(
                div()
                    .id("worktree-list-scroll")
                    .max_h(px(90.0))
                    .overflow_y_scroll()
                    .children(worktree_rows.into_iter().map(|(index, entry)| {
                        let target = entry.path.clone();
                        let open_path = target.clone();
                        let remove_path = target.clone();
                        let is_active = workspace_root == target;
                        let removing = self.worktree_operation_running(&target);
                        let progress = self.render_worktree_progress(&target, locale);
                        let removable = !entry.is_primary && !entry.locked && !entry.prunable && !is_active;
                        let label = entry.branch.unwrap_or_else(|| {
                            if entry.detached { "Detached HEAD".into() } else { "(unnamed)".into() }
                        });
                        div()
                            .id(("worktree-row", index))
                            .flex()
                            .flex_col()
                            .py_1()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        gpui_kit::component::list::ListItem::new(("worktree-open", index))
                                            .flex_1().min_w_0().py_0().h(px(28.0)).text_sm()
                                            .selected(is_active)
                                            .accessibility_label(format!("{} · {}", label, target.display()))
                                            .child(div().min_w_0().truncate().child(label))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.switch_workspace(open_path.clone(), cx);
                                            })),
                                    )
                                    .child(if removable {
                                        native_components::action_button(
                                            ("worktree-remove", index),
                                            if removing { tr(locale, "Removing...") } else { tr(locale, "Remove") },
                                            false, false,
                                        ).loading(removing).disabled(removing || worktree_busy || self.mcp_workspace_create_busy)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.remove_worktree(remove_path.clone(), window, cx);
                                            }))
                                            .into_any_element()
                                    } else {
                                        div().text_xs().text_color(rgb(MUTED))
                                            .child(if entry.is_primary { tr(locale, "Main") } else if is_active { tr(locale, "Active") } else { tr(locale, "Locked") })
                                            .into_any_element()
                                    }),
                            )
                            .children(progress)
                            .child(div().text_xs().text_color(rgb(MUTED)).child(target.display().to_string()))
                    })),
            )
            .child(if let Some(error) = worktree_error {
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr_message(locale, &format!("Worktrees: {error}")))
                    .into_any_element()
            } else {
                div().h(px(0.0)).into_any_element()
            })
            )
            .child(
                div()
                    .id("projects-sidebar-footer")
                    .h(px(SECTION_HEADER_HEIGHT))
                    .flex_shrink_0()
                    .px_1()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("projects-footer-add-project").outline().small()
                            .child(icon(UiIcon::NewFolder, 15.0, TEXT))
                            .label(tr(self.settings_menu_locale, "Add Project"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.pick_workspace(cx);
                            })),
                    )
            )
    }
}

/// "Show Tab Titles in Sidebar" is off by default. A title the user typed is
/// always shown, because it was chosen for exactly this tab.
fn sidebar_agent_title<'a>(
    title: Option<&'a str>,
    manual: bool,
    show_titles: bool,
    agent: &'a str,
) -> &'a str {
    title
        .filter(|title| (manual || show_titles) && !title.trim().is_empty())
        .unwrap_or(agent)
}

#[cfg(test)]
mod sidebar_title_tests {
    use super::sidebar_agent_title;

    #[test]
    fn tab_titles_need_the_setting_unless_typed_by_the_user() {
        assert_eq!(sidebar_agent_title(Some("Fix"), false, false, "Codex"), "Codex");
        assert_eq!(sidebar_agent_title(Some("Fix"), false, true, "Codex"), "Fix");
        assert_eq!(sidebar_agent_title(Some("Mine"), true, false, "Codex"), "Mine");
        assert_eq!(sidebar_agent_title(Some(" "), true, true, "Codex"), "Codex");
        assert_eq!(sidebar_agent_title(None, false, true, "Codex"), "Codex");
    }
}
