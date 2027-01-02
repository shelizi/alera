use super::*;

#[derive(Clone)]
pub(super) struct TerminalTabDrag {
    pub(super) handle: String,
    pub(super) workspace_generation: u64,
    /// The drag must never select a newer Host tab that recycled this handle.
    pub(super) target: Option<TerminalTabContextTarget>,
}

pub(super) struct TerminalTabDragPreview {
    pub(super) label: String,
}

#[derive(Clone)]
pub(super) struct MixedTabDrag {
    pub(super) identity: WorkbenchTabIdentity,
    pub(super) workspace_generation: u64,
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

impl Workbench {
    /// Both Classic workbench panes use this same chip behavior. Only
    /// WorkbenchPaneLayout decides which pane renders an identity; this
    /// presentation never owns, clones or terminates Host PTYs or Editors.
    pub(super) fn render_mixed_tab_chip(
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
                        native_agent_context_ui::with_agent_tooltip(chip, text)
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
                            .map(|label| {
                                if is_agent_tooltip {
                                    native_agent_context_ui::with_agent_tooltip(label, tab_tooltip_title)
                                } else {
                                    label.tooltip(move |window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(
                                            tab_tooltip_title.clone(),
                                        )
                                        .build(window, cx)
                                    })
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
    pub(super) fn sync_mixed_tabs(&mut self, cx: &mut Context<Self>) {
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
            let title = self.shown_tab_title(&target, &tab.title);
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
                        .and_then(|session| session.shown_state())
                } else {
                    None
                },
                interrupted: is_agent
                    && inventory_current
                    && tab.running
                    && agent_session
                        .is_some_and(|session| session.running && session.shown_interrupted()),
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
    pub(super) fn transfer_editor_to_pane(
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

    pub(super) fn unsplit_mixed_panes(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn mixed_tab_is_current(&self, id: &WorkbenchTabIdentity, cx: &App) -> bool {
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

    pub(super) fn focus_mixed_tab(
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
    pub(super) fn focus_mixed_terminal_pane(&mut self, pane: PaneSlot, cx: &mut Context<Self>) -> bool {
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
}
