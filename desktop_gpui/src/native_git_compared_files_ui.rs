use super::*;

impl Workbench {
    /// A branch checked out in another linked worktree must be opened there
    /// rather than checked out in this worktree. Recheck Git HEAD on click to
    /// reject stale context-menu targets before switching the workspace.
    pub(super) fn open_graph_branch_worktree(&mut self, branch: &str, cx: &mut Context<Self>) -> bool {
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

    pub(super) fn compare_git_branch_files(
        &mut self,
        selected: String,
        direction: CompareDirection,
        cx: &mut Context<Self>,
    ) {
        self.start_git_branch_comparison(selected, direction, false, cx);
    }

    /// Central Git Graph compares complete committed tips in either direction.
    /// The existing Source Control comparator keeps its merge-base semantics.
    pub(super) fn compare_git_center_branch_files(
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
    pub(super) fn open_git_compared_original_tab(&mut self, index: usize, cx: &mut Context<Self>) {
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

    pub(super) fn preview_git_compared_all(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn preview_git_compared_file(&mut self, index: usize, original: bool, cx: &mut Context<Self>) {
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
    pub(super) fn ensure_graph_full_preview(&mut self, cx: &mut Context<Self>) {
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
    pub(super) fn request_graph_full_page(
        &mut self,
        page: usize,
        expected: &Arc<native_git_graph_compare_ui::CenterBranchPatch>,
        generation: u64,
        ticket: u64,
        cx: &mut Context<Self>,
    ) {
        self.request_graph_page(page, expected, generation, ticket, false, None, cx);
    }

    pub(super) fn request_graph_search_page(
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

    pub(super) fn request_graph_page(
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
    pub(super) fn preview_git_graph_commit(&mut self, oid: String, cx: &mut Context<Self>) {
        self.git_graph_range_anchor = None;
        if !self.git_history_tab_open || !self.git_graph_center_open {
            self.open_center_git_graph(cx);
        }
        let intent = ComparisonIntent::Commit(oid.clone());
        self.preview_git_graph_selection(oid, intent, cx);
    }

    pub(super) fn preview_git_graph_selection(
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
}
