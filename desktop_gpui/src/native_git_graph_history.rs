use super::*;

impl Workbench {
    /// Repository scope for the history of one workspace file.
    fn git_history_scope_for(&self, relative: &Path) -> Option<String> {
        let scope = self.git_scope()?;
        relative.starts_with(&scope).then_some(scope)
    }

    pub(super) fn refresh_git_history(&mut self, cx: &mut Context<Self>) {
        self.load_git_history(None, cx);
    }

    pub(super) fn refresh_git_history_background(&mut self, cx: &mut Context<Self>) {
        self.load_git_history_with_page_anchor(None, None, true, cx);
    }

    /// Installing the selected graph is the success boundary for MCP:
    /// a queued background read is NOT a visible Git Graph.
    pub(super) fn load_git_history(
        &mut self,
        mcp_command: Option<NativeMcpUiCommand>,
        cx: &mut Context<Self>,
    ) {
        self.load_git_history_with_page_anchor(mcp_command, None, false, cx);
    }

    /// Only explicit page expansion is allowed to migrate an existing
    /// range anchor. Ordinary refresh and perspective changes invalidate it.
    fn load_git_history_with_page_anchor(
        &mut self,
        mcp_command: Option<NativeMcpUiCommand>,
        page_anchor: Option<native_git_graph_rows_ui::GraphRangeAnchor>,
        background: bool,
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
        let retained_current_graph = self
            .git_graph_render_cache
            .as_ref()
            .is_some_and(|cache| cache.retains_perspective(generation, &options));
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
        let previous_snapshot = retained_current_graph
            .then(|| self.git_history.clone())
            .flatten();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.git_history_cancel.store(true, Ordering::Release);
        self.git_history_cancel = Arc::clone(&cancelled);
        self.git_history_request = self.git_history_request.wrapping_add(1);
        let request = self.git_history_request;
        let previous_anchor = if background && retained_current_graph {
            self.git_graph_range_anchor.take().filter(|anchor| {
                anchor.generation == generation
                    && anchor.request == request.wrapping_sub(1)
                    && anchor.perspective.same_history_perspective(&options)
                    && self.git_history_tab_open
                    && anchor.filter == self.git_graph_search_input.read(cx).query()
            })
        } else {
            self.git_graph_range_anchor = None;
            None
        };
        self.git_graph_range_anchor = page_anchor
            .filter(|anchor| {
                anchor.generation == generation
                    && anchor.perspective.same_history_perspective(&options)
                    && self.git_history_tab_open
                    && anchor.filter == self.git_graph_search_input.read(cx).query()
            })
            .or(previous_anchor)
            .map(|mut anchor| {
                anchor.request = request;
                anchor
            });
        self.git_history_loading = true;
        self.git_history_background_loading = background;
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
                    let cache = if previous_snapshot
                        .as_deref()
                        .is_some_and(|previous| previous.same_display_content(&history))
                    {
                        None
                    } else {
                        Some(
                            native_git_graph_rows_ui::GitGraphViewCache::prepare_reusing(
                                &history,
                                &options,
                                generation,
                                request,
                                &filter,
                                previous_graph.as_deref(),
                                &is_cancelled,
                            )
                            .ok_or_else(|| "Git Graph preparation cancelled".to_owned())?,
                        )
                    };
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
                view.git_history_background_loading = false;
                let refresh_after = std::mem::take(&mut view.git_history_watch_pending);
                let mut applied = false;
                match result {
                    Ok((history, cache)) => {
                        if let Some(mut cache) = cache {
                            let previous_dense_controls = view
                                .git_graph_render_cache
                                .as_ref()
                                .is_some_and(|previous| {
                                    previous.prepared.lane_count > 12
                                        && !previous.sparse_search
                                        && previous.prepared.topology_error.is_none()
                                });
                            let next_dense_controls = cache.prepared.lane_count > 12
                                && !cache.sparse_search
                                && cache.prepared.topology_error.is_none();
                            let previous_range_hint =
                                view.current_graph_range_anchor(cx).is_some();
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
                            let next_range_hint = view.current_graph_range_anchor(cx).is_some();
                            let external_top_delta = (next_dense_controls as i32
                                - previous_dense_controls as i32)
                                as f32
                                * native_git_graph_center_ui::DENSE_RAIL_CONTROL_HEIGHT
                                + (next_range_hint as i32 - previous_range_hint as i32) as f32
                                    * native_git_graph_rows_ui::GRAPH_RANGE_HINT_HEIGHT;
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
                                view.restore_git_graph_reading_position(
                                    &mut cache,
                                    &history,
                                    &filter,
                                    external_top_delta,
                                );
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
                        } else {
                            let unchanged = view.git_graph_render_cache.as_ref().is_some_and(|cache| {
                                cache.retains_perspective(
                                    view.workspace_generation,
                                    &view.git_history_options,
                                ) && view.git_history.as_ref().is_some_and(|previous| {
                                    previous.same_display_content(&history)
                                })
                            });
                            if unchanged {
                                view.git_history_error = None;
                                applied = view.git_history_open
                                    && (mcp_command.is_none()
                                        || (view.git_history_tab_open
                                            && view.mcp_git_history_instance.current().is_some()
                                            && view
                                                .mixed_panes
                                                .active_in(view.mixed_panes.focused_pane())
                                                == Some(&WorkbenchTabIdentity::GitHistory)));
                            } else {
                                view.git_history = None;
                                view.git_ref_lookup.get_mut().take();
                                view.git_graph_render_cache = None;
                                view.git_graph_range_anchor = None;
                                view.git_history_error = Some(
                                    "Git Graph refresh lost its retained history".into(),
                                );
                            }
                        }
                    }
                    Err(error) => {
                        let retained = view.git_graph_render_cache.as_ref().is_some_and(|cache| {
                            cache.retains_perspective(
                                view.workspace_generation,
                                &view.git_history_options,
                            )
                        });
                        if !retained {
                            view.git_graph_range_anchor = None;
                            view.git_history = None;
                            view.git_ref_lookup.get_mut().take();
                            view.git_graph_render_cache = None;
                        }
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
                    view.refresh_git_history_background(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        if !background {
            cx.notify();
        }
    }

    pub(super) fn load_more_git_history(&mut self, cx: &mut Context<Self>) {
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
        self.load_git_history_with_page_anchor(None, anchor, false, cx);
    }

    pub(super) fn search_all_git_history(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn exit_git_history_search(&mut self, cx: &mut Context<Self>) {
        if self.git_history_options.search_query.take().is_some() {
            self.git_history_options.max_commits = 0;
            self.refresh_git_history(cx);
        }
    }

    /// Human-facing counterpart to MCP open_git_graph.filePath/gitDiffRoot:
    /// view the selected Explorer file or folder history in the same bounded
    /// read-only Native Git Graph, without modifying the Git repository.
    pub(super) fn open_explorer_selection_history(&mut self, cx: &mut Context<Self>) {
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
    pub(super) fn open_git_change_file_history(&mut self, relative: &Path, cx: &mut Context<Self>) {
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
}
