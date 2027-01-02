use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MixedContextAction {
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

impl Workbench {
    /// One review covers the exact requested tabs, including Close Others
    /// and Close to Right. All process inspection is off the UI thread.
    pub(super) fn review_and_close_tabs(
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
            dialog.title(tr(locale,"Close Busy Terminals?")).width(px(480.))
                .description(div().flex().flex_col().gap_2()
                    .child(tr_message(locale, &format!("Closing {} selected tab(s) will terminate their terminal sessions. Stop and close?",ids.len())))
                    .children(warnings.iter().take(12).cloned().map(|warning|div().text_sm().child(warning)))
                    .children((warnings.len()>12).then(||div().text_sm().child(tr_message(locale, &format!("{} more busy or unverified terminal(s)",warnings.len()-12))))))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Stop And Close"),
                    false,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                    let _=owner.update(cx,|view,cx|view.close_reviewed_tabs(&ids,&confirmed,cx));
                    }),
                ))
                .on_ok(|_, _, _| false)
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

    pub(super) fn request_close_mixed_tab(
        &mut self,
        id: &WorkbenchTabIdentity,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mixed_tab_is_current(id, cx) {
            self.request_close_tabs(vec![id.clone()], window, cx);
        }
    }

    pub(super) fn close_mixed_tab(&mut self, id: &WorkbenchTabIdentity, cx: &mut Context<Self>) {
        self.close_mixed_tab_with_discard(id, false, cx);
    }

    pub(super) fn close_mixed_tab_with_discard(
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
                self.git_history_background_loading = false;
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
    pub(super) fn drop_mixed_tab_on_strip_tail(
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

    pub(super) fn reorder_mixed_tab(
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

    pub(super) fn apply_mixed_tab_context(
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
}
