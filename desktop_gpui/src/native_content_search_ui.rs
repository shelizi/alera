use super::*;

impl Workbench {
    pub(super) fn toggle_content_search_action(
        &mut self,
        _: &ToggleContentSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_content_search_panel(window, cx);
    }

    pub(super) fn run_content_search_action(
        &mut self,
        _: &RunContentSearch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_sidebar_view == RightSidebarView::Search {
            self.search_project_contents(cx);
        }
    }

    /// Open Classic's dedicated Search panel using the existing safe
    /// cross-worktree content-search engine. Switching tabs retains results;
    /// changing workspaces still invalidates in-flight searches.
    pub(super) fn open_content_search_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::Search;
        self.right_sidebar_visible = true;
        self.explorer_context_menu = None;
        if self.content_query.is_none() {
            self.content_query =
                Some(cx.new(|cx| QuickOpenInput::with_placeholder("Search in files…", cx)));
        }
        if self.content_search_subscriptions.is_empty() {
            self.install_content_search_observers(cx);
        }
        if let Some(input) = &self.content_query {
            window.focus(&input.read(cx).focus_handle(cx), cx);
        }
        self.save_sidebar_layout(cx);
        cx.notify();
    }

    pub(super) fn clear_content_search_matches(&mut self) {
        self.content_collapsed_files.clear();
        self.content_collapsed_dirs.clear();
        self.content_matches = Arc::default();
        self.content_results_scroll
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
    }

    pub(super) fn refresh_content_search_options(&mut self, cx: &mut Context<Self>) {
        if self
            .content_query
            .as_ref()
            .is_some_and(|input| !input.read(cx).query().is_empty())
        {
            self.search_project_contents(cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn render_grouped_content_results(
        &self,
        matches: Arc<Vec<WorktreeContentMatch>>,
        generation: u64,
        all_worktrees: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let collapsed = self.content_collapsed_files.clone();
        let collapsed_dirs = self.content_collapsed_dirs.clone();
        let tree = self.content_view_as_tree;
        let rows = content_display_rows(&matches, &collapsed, &collapsed_dirs, tree, all_worktrees);
        gpui::uniform_list(
            "content-search-virtual",
            rows.len(),
            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let row = rows.get(i)?.clone();
                        let snapshot = Arc::clone(&matches);
                        let height = px(GROUPED_CONTENT_ROW_HEIGHT);
                        Some(match row {
                            ContentDisplayRow::Directory {
                                key,
                                first,
                                count,
                                depth,
                            } => {
                                let hit = matches.get(first)?;
                                let is_collapsed = collapsed_dirs.contains(&key);
                                let name = key
                                    .1
                                    .file_name()
                                    .map(|part| part.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| {
                                        hit.branch
                                            .clone()
                                            .unwrap_or_else(|| hit.root.display().to_string())
                                    });
                                let detail = format!("{} · {}", key.1.display(), hit.label());
                                gpui_kit::component::list::ListItem::new((
                                    "content-search-directory",
                                    i,
                                ))
                                .w_full()
                                .min_w_0()
                                .h(height)
                                .pl(px(4. + 14. * depth.min(12) as f32))
                                .pr_1()
                                .py_0()
                                .accessibility_label(detail.clone())
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(detail.clone())
                                        .build(window, cx)
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(icon(
                                            if is_collapsed {
                                                UiIcon::ChevronRight
                                            } else {
                                                UiIcon::ChevronDown
                                            },
                                            12.,
                                            MUTED,
                                        ))
                                        .child(icon(
                                            if is_collapsed {
                                                UiIcon::Folder
                                            } else {
                                                UiIcon::FolderOpen
                                            },
                                            14.,
                                            MUTED,
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(count.to_string()),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.workspace_generation != generation
                                        || !Arc::ptr_eq(&this.content_matches, &snapshot)
                                        || !this.content_view_as_tree
                                    {
                                        return;
                                    }
                                    if !this.content_collapsed_dirs.remove(&key) {
                                        this.content_collapsed_dirs.insert(key.clone());
                                    }
                                    cx.notify();
                                }))
                                .into_any_element()
                            }
                            ContentDisplayRow::File {
                                first,
                                count,
                                depth,
                            } => {
                                let hit = matches.get(first)?;
                                let key = content_file_key(hit);
                                let is_collapsed = collapsed.contains(&key);
                                let name = hit
                                    .hit
                                    .path
                                    .file_name()
                                    .map(|part| part.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| hit.hit.path.display().to_string());
                                let parent = hit
                                    .hit
                                    .path
                                    .parent()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default();
                                let detail =
                                    format!("{} · {}", hit.hit.path.display(), hit.label());
                                let subtitle = if tree {
                                    String::new()
                                } else if all_worktrees {
                                    format!(
                                        "{} · {}",
                                        hit.branch.as_deref().unwrap_or("worktree"),
                                        parent
                                    )
                                } else {
                                    parent
                                };
                                gpui_kit::component::list::ListItem::new((
                                    "content-search-file",
                                    first,
                                ))
                                .w_full()
                                .min_w_0()
                                .h(height)
                                .pl(px(4. + 14. * depth.min(12) as f32))
                                .pr_1()
                                .py_0()
                                .accessibility_label(detail.clone())
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(detail.clone())
                                        .build(window, cx)
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(icon(
                                            if is_collapsed {
                                                UiIcon::ChevronRight
                                            } else {
                                                UiIcon::ChevronDown
                                            },
                                            12.,
                                            MUTED,
                                        ))
                                        .child(explorer_file_icon_element(
                                            &name, false, false, 14., MUTED,
                                        ))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(name),
                                        )
                                        .when(!tree, |row| {
                                            row.child(
                                                div()
                                                    .min_w_0()
                                                    .flex_1()
                                                    .truncate()
                                                    .text_xs()
                                                    .text_color(rgb(MUTED))
                                                    .child(subtitle),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(count.to_string()),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.workspace_generation != generation
                                        || !Arc::ptr_eq(&this.content_matches, &snapshot)
                                    {
                                        return;
                                    }
                                    if !this.content_collapsed_files.remove(&key) {
                                        this.content_collapsed_files.insert(key.clone());
                                    }
                                    cx.notify();
                                }))
                                .into_any_element()
                            }
                            ContentDisplayRow::Match { index, depth } => {
                                let hit = matches.get(index)?.clone();
                                let position = format!("{}:{}", hit.hit.line, hit.hit.column);
                                let detail = format!(
                                    "{}:{} · {}\n{}",
                                    hit.hit.path.display(),
                                    position,
                                    hit.label(),
                                    hit.hit.snippet
                                );
                                let (snippet, match_range) = hit.hit.display_snippet();
                                let highlighted =
                                    gpui::StyledText::new(snippet).with_highlights([(
                                        match_range,
                                        gpui::HighlightStyle {
                                            background_color: Some(
                                                rgb(alera_gpui_desktop::visual_tokens::ACCENT)
                                                    .into(),
                                            ),
                                            color: Some(rgb(BG).into()),
                                            font_weight: Some(gpui::FontWeight::SEMIBOLD),
                                            ..Default::default()
                                        },
                                    )]);
                                let row_item = gpui_kit::component::list::ListItem::new((
                                    "content-search-result",
                                    index,
                                ))
                                .w_full()
                                .min_w_0()
                                .h(height)
                                .pl(px(11. + 14. * depth.min(12) as f32))
                                .pr_1()
                                .py_0()
                                .accessibility_label(detail.clone())
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(detail.clone())
                                        .build(window, cx)
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(position),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex_1()
                                                .truncate()
                                                .text_xs()
                                                .child(highlighted),
                                        ),
                                )
                                .on_click(cx.listener({
                                    let hit = hit.clone();
                                    let snapshot = Arc::clone(&snapshot);
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        if this.workspace_generation == generation
                                            && Arc::ptr_eq(&this.content_matches, &snapshot)
                                        {
                                            this.open_content_search_hit_with_mode(
                                                &hit,
                                                Self::is_open_beside_modifier(&event.modifiers()),
                                                window,
                                                cx,
                                            );
                                        }
                                    }
                                }));
                                let menu_owner = cx.entity().downgrade();
                                let menu_snapshot = Arc::clone(&snapshot);
                                div()
                                    .id(("content-search-result-menu", index))
                                    .w_full()
                                    .child(row_item)
                                    .context_menu(move |menu, _, cx| {
                                        Self::mark_native_context_menu_open(&menu_owner, cx);
                                        let locale = menu_owner
                                            .upgrade()
                                            .map(|entity| entity.read(cx).settings_menu_locale)
                                            .unwrap_or_else(|| UiLocale::from_preference("system"));
                                        let owner = menu_owner.clone();
                                        let hit = hit.clone();
                                        let snapshot = Arc::clone(&menu_snapshot);
                                        menu.item(
                                            gpui_kit::component::menu::PopupMenuItem::new(tr(
                                                locale,
                                                "Open in Other Pane",
                                            ))
                                            .on_click(move |_, window, cx| {
                                                let _ = owner.update(cx, |this, cx| {
                                                    if this.workspace_generation == generation
                                                        && Arc::ptr_eq(
                                                            &this.content_matches,
                                                            &snapshot,
                                                        )
                                                    {
                                                        this.open_content_search_hit_with_mode(
                                                            &hit, true, window, cx,
                                                        );
                                                    }
                                                });
                                            }),
                                        )
                                    })
                                    .into_any_element()
                            }
                        })
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.content_results_scroll)
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    }

    pub(super) fn content_search_input_snapshot(&self, cx: &App) -> (String, String, String) {
        (
            self.content_query
                .as_ref()
                .map(|input| input.read(cx).query().to_owned())
                .unwrap_or_default(),
            self.content_include_input.read(cx).query().to_owned(),
            self.content_exclude_input.read(cx).query().to_owned(),
        )
    }

    pub(super) fn install_content_search_observers(&mut self, cx: &mut Context<Self>) {
        self.content_search_subscriptions.clear();
        self.content_input_snapshot = self.content_search_input_snapshot(cx);
        let Some(query) = self.content_query.clone() else {
            return;
        };
        let inputs = [
            query,
            self.content_include_input.clone(),
            self.content_exclude_input.clone(),
        ];
        for input in inputs {
            self.content_search_subscriptions
                .push(cx.observe(&input, |view, _, cx| {
                    view.schedule_content_search(cx);
                }));
        }
    }

    pub(super) fn cancel_content_search_worker(&mut self) {
        if let Some(token) = self.content_search_cancel.take() {
            token.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub(super) fn content_search_inputs_composing(&self, cx: &App) -> bool {
        self.content_query
            .as_ref()
            .is_some_and(|input| input.read(cx).composing())
            || self.content_include_input.read(cx).composing()
            || self.content_exclude_input.read(cx).composing()
    }

    pub(super) fn content_search_has_path_filters(&self, cx: &App) -> bool {
        !self
            .content_include_input
            .read(cx)
            .query()
            .trim()
            .is_empty()
            || !self
                .content_exclude_input
                .read(cx)
                .query()
                .trim()
                .is_empty()
            || self.content_include_ignored
    }

    fn schedule_content_search(&mut self, cx: &mut Context<Self>) {
        if self.workspace_replace.is_some() || self.content_search_inputs_composing(cx) {
            return;
        }
        let snapshot = self.content_search_input_snapshot(cx);
        if snapshot == self.content_input_snapshot {
            return;
        }
        self.content_input_snapshot = snapshot;
        self.cancel_content_search_worker();
        self.content_request = self.content_request.wrapping_add(1);
        self.clear_content_search_matches();
        self.content_error = None;
        self.content_truncated = false;
        self.content_searched_query.clear();
        self.content_worktrees_searched = 0;
        self.content_worktrees_skipped = 0;
        let query_empty = self.content_input_snapshot.0.trim().is_empty();
        self.content_loading = !query_empty;
        cx.notify();
        if query_empty {
            return;
        }
        let ticket = self.content_request;
        let generation = self.workspace_generation;
        let delay = if self.content_search_options.regex {
            250
        } else {
            120
        };
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation == generation
                    && view.content_request == ticket
                    && view.workspace_replace.is_none()
                    && !view.content_search_inputs_composing(cx)
                {
                    view.search_project_contents(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn search_project_contents(&mut self, cx: &mut Context<Self>) {
        self.search_project_contents_inner(false, cx);
    }

    pub(super) fn search_project_contents_inner(&mut self, retain: bool, cx: &mut Context<Self>) {
        if self.workspace_replace.is_some() {
            self.request_workspace_replace_preview(cx);
            return;
        }
        if self.content_search_inputs_composing(cx) {
            return;
        }
        self.content_input_snapshot = self.content_search_input_snapshot(cx);
        self.content_watch_pending = false;
        self.cancel_content_search_worker();
        let Some(query) = self
            .content_query
            .as_ref()
            .map(|input| input.read(cx).query().trim().to_owned())
        else {
            return;
        };
        self.content_request = self.content_request.wrapping_add(1);
        let ticket = self.content_request;
        let retain = retain && self.content_searched_query == query && !query.is_empty();
        if !retain {
            self.clear_content_search_matches();
            self.content_truncated = false;
            self.content_worktrees_searched = 0;
            self.content_worktrees_skipped = 0;
        }
        self.content_error = None;
        self.content_searched_query = query.clone();
        if query.is_empty() {
            self.content_loading = false;
            self.content_error = Some("Type text to search within workspace files".into());
            cx.notify();
            return;
        }
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        let scope = self.content_search_scope;
        let options = self.content_search_options;
        let filters = SearchPathFilters {
            include: self.content_input_snapshot.1.clone(),
            exclude: self.content_input_snapshot.2.clone(),
            include_ignored: self.content_include_ignored,
        };
        let cancellation = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.content_search_cancel = Some(cancellation.clone());
        self.content_loading = true;
        cx.spawn(async move |view, cx| {
            // Git worktree discovery, directory walking, decoding and content
            // matching all run off the GPUI UI thread. Results retain the
            // owning checkout so same-relative-path hits never get swapped.
            let result = cx
                .background_spawn(async move {
                    search_worktree_contents_with_filters(
                        &root,
                        &query,
                        scope,
                        options,
                        &filters,
                        &cancellation,
                    )
                })
                .await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.content_request != ticket {
                    return;
                }
                view.content_loading = false;
                view.content_search_cancel = None;
                match result {
                    Ok(results) => {
                        view.content_matches = Arc::new(results.matches);
                        view.content_truncated = results.truncated;
                        view.content_worktrees_searched = results.searched_worktrees;
                        view.content_worktrees_skipped = results.skipped_worktrees;
                        view.content_error = None;
                    }
                    Err(error) => {
                        if !retain {
                            view.clear_content_search_matches();
                            view.content_truncated = false;
                        }
                        view.content_error = Some(format!("Content search failed: {error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_content_search_hit(
        &mut self,
        hit: &WorktreeContentMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_content_search_hit_with_mode(hit, false, window, cx);
    }

    fn open_content_search_hit_with_mode(
        &mut self,
        hit: &WorktreeContentMatch,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A UI event can arrive after a new search has replaced the results.
        // Never switch worktrees or open a stale result from an old snapshot.
        if !self.content_matches.iter().any(|item| item == hit) {
            self.model.set_status("Search result changed; rerun search");
            cx.notify();
            return;
        }
        if !beside {
            if let Ok(path) = hit.checked_path() {
                let source = native_external_editor_ui::CodeOpenSource::Search {
                    hit: hit.clone(),
                    ticket: self.content_request,
                    inputs: self.content_search_input_snapshot(cx),
                };
                if self.request_default_code_open(&path, source, false, window, cx) {
                    return;
                }
            }
        }
        self.open_checked_search_hit_with_mode(hit, beside, window, cx);
    }

    /// Shared path validation, safe cross-worktree routing and Editor cursor
    /// navigation used by both the Search and Text References panels.
    pub(super) fn open_checked_search_hit(
        &mut self,
        hit: &WorktreeContentMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_checked_search_hit_with_mode(hit, false, window, cx)
    }

    pub(super) fn open_checked_search_hit_with_mode(
        &mut self,
        hit: &WorktreeContentMatch,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.cancel_implicit_code_open();
        let path = match hit.checked_path() {
            Ok(path) => path,
            Err(error) => {
                self.model.set_status(format!(
                    "Search result is unavailable: {error}; rerun search"
                ));
                cx.notify();
                return false;
            }
        };
        let owner = hit.root.clone();
        let line = hit.hit.line;
        let column = hit.hit.column;
        if worktree_hit_requires_switch(self.model.root(), hit) {
            // Keep the existing dirty-buffer, running Host and Git safety
            // gates. Do not fabricate a success if workspace switch refused.
            self.switch_workspace(owner.clone(), cx);
            if self.model.root() != owner {
                cx.notify();
                return false;
            }
        }
        if let Some(opened) = self.focus_detached_editor_path(&path, Some((line, column)), cx) {
            return opened;
        }
        if beside {
            if !self.open_file_beside(&path, window, cx) {
                return false;
            }
        } else if let Some((pane, instance)) = self.editor_instance_for_path(&path, cx) {
            if !self.focus_editor_instance(pane, instance, cx) {
                return false;
            }
            self.preview_editors.remove(&instance);
            self.release_primary_center_overlays(pane);
            self.explorer_preview_active = false;
        } else {
            if !self.model.open_path(&path) {
                self.model.set_status(
                    "Search result belongs to this worktree but could not be opened; rerun search",
                );
                cx.notify();
                return false;
            }
            self.open_editor(cx);
        }
        let Some(editor) = self.focused_editor().filter(|owner| {
            let editor = owner.read(cx);
            !editor.tabs_empty() && editor.document().path() == Some(path.as_path())
        }) else {
            self.model
                .set_status("Search result could not activate its exact Native Editor");
            cx.notify();
            return false;
        };
        let opened = match editor.update(cx, |editor, cx| {
            editor.navigate_to_content_hit_in_window(&path, line, column, window, cx)
        }) {
            Ok(()) => {
                window.focus(&editor.read(cx).focus_handle(cx), cx);
                true
            }
            Err(error) => {
                self.model.set_status(format!(
                    "Cannot navigate to search result {line}:{column}: {error}; rerun search"
                ));
                false
            }
        };
        self.persist_session();
        cx.notify();
        opened
    }
}
