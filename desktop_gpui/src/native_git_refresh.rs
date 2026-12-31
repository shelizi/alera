use super::*;

impl Workbench {
    pub(super) fn start_git_watch(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn pump_git_watch(&mut self, cx: &mut Context<Self>) {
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
    pub(super) fn refresh_watched_explorer(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn refresh_git(&mut self, cx: &mut Context<Self>) {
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
                            if view.git_snapshot.is_none() {
                                view.git_local_branches.clear();
                            }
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
        let filter = self.git_graph_search_input.read(cx).query().to_owned();
        self.preserve_graph_scroll_for_working_boundary_change(&snapshot, &filter);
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
}
