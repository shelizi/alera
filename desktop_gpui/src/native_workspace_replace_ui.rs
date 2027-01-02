//! Native Replace in Files panel. All writes are to an explicit immutable
//! preview of the current checkout. Editor checks and each atomic replacement
//! share a foreground callback so another GPUI edit cannot slip between them.
use super::*;
use alera_gpui_desktop::editor::same_editor_path;
use alera_gpui_desktop::workspace_replace::{
    preview_workspace_replace_with_options, ReplaceMatchOptions, ReplaceSelection, ReplaceWorkItem, WorkspaceReplacePreview,
};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

pub(super) struct NativeWorkspaceReplace {
    input: Entity<QuickOpenInput>,
    ticket: u64,
    query: String,
    replacement: String,
    filters: SearchPathFilters,
    options: ReplaceMatchOptions,
    preview_cancel: Option<Arc<AtomicBool>>,
    preview: Option<Arc<WorkspaceReplacePreview>>,
    loading: bool,
    applying: bool,
    cancelled: bool,
    message: Option<String>,
    _subscriptions: Vec<gpui::Subscription>,
}

fn affected_dirty_path(paths: &[PathBuf], editor_path: &Path, dirty: bool) -> bool {
    dirty
        && paths
            .iter()
            .any(|target| same_editor_path(target, editor_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affected_dirty_buffers_block_replacement_but_unrelated_edits_do_not() {
        let files = [
            PathBuf::from("workspace/src/a.rs"),
            PathBuf::from("workspace/src/b.rs"),
        ];
        assert!(affected_dirty_path(
            &files,
            Path::new("workspace/src/a.rs"),
            true
        ));
        assert!(!affected_dirty_path(
            &files,
            Path::new("workspace/src/a.rs"),
            false
        ));
        assert!(!affected_dirty_path(
            &files,
            Path::new("other/src/a.rs"),
            true
        ));
        assert!(!affected_dirty_path(
            &files,
            Path::new("workspace/src/a.rs.bak"),
            true
        ));
        #[cfg(windows)]
        assert!(affected_dirty_path(
            &files,
            Path::new("WORKSPACE/src/A.rs"),
            true
        ));
    }
}

impl Drop for NativeWorkspaceReplace {
    fn drop(&mut self) {
        if let Some(cancel) = self.preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl Workbench {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn smoke_replace_input(&self) -> Option<Entity<QuickOpenInput>> {
        self.workspace_replace.as_ref().map(|state| state.input.clone())
    }

    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn smoke_replace_preview(&self) -> Option<&WorkspaceReplacePreview> {
        self.workspace_replace.as_ref()?.preview.as_deref()
    }

    fn workspace_replace_filters(&self, cx: &App) -> SearchPathFilters {
        SearchPathFilters {
            include: self.content_include_input.read(cx).query().to_owned(),
            exclude: self.content_exclude_input.read(cx).query().to_owned(),
            include_ignored: self.content_include_ignored,
        }
    }

    pub(super) fn workspace_replace_applying(&self) -> bool {
        self.workspace_replace
            .as_ref()
            .is_some_and(|state| state.applying)
    }

    fn next_workspace_replace_ticket(&mut self) -> u64 {
        self.workspace_replace_ticket = self.workspace_replace_ticket.wrapping_add(1);
        self.workspace_replace_ticket
    }

    pub(super) fn replace_in_files_shortcut(
        &mut self,
        _: &ReplaceInFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_workspace_replace(window, cx);
    }

    pub(super) fn open_workspace_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.workbench_shortcut_ready(window, cx)
            || self.terminal_input.read(cx).composing()
            || self.secondary_terminal_input.read(cx).composing()
            || self
                .all_editor_owners()
                .any(|editor| !editor.read(cx).can_receive_tab(cx))
            || self.content_search_inputs_composing(cx)
        {
            return;
        }
        self.open_content_search_panel(window, cx);
        self.content_search_scope = WorktreeContentScope::Current;
        if self.workspace_replace.is_none() {
            self.content_details_visible |= self.content_search_has_path_filters(cx);
            let Some(query_input) = self.content_query.clone() else {
                return;
            };
            // Retire any outstanding cross-worktree read-only search.
            self.cancel_content_search_worker();
            self.content_request = self.content_request.wrapping_add(1);
            self.content_loading = false;
            self.clear_content_search_matches();
            self.content_error = None;
            self.content_truncated = false;
            self.content_searched_query.clear();
            let locale = self.settings_menu_locale;
            let input = cx.new(|cx| {
                QuickOpenInput::with_placeholder(tr(locale, "Replace with (empty deletes)"), cx)
            });
            let ticket = self.next_workspace_replace_ticket();
            let subscriptions = vec![
                cx.observe(&query_input, |view: &mut Workbench, _, cx| {
                    view.workspace_replace_input_changed(cx)
                }),
                cx.observe(&input, |view: &mut Workbench, _, cx| {
                    view.workspace_replace_input_changed(cx)
                }),
                cx.observe(&self.content_include_input, |view: &mut Workbench, _, cx| {
                    view.workspace_replace_input_changed(cx)
                }),
                cx.observe(&self.content_exclude_input, |view: &mut Workbench, _, cx| {
                    view.workspace_replace_input_changed(cx)
                }),
            ];
            self.workspace_replace = Some(NativeWorkspaceReplace {
                query: query_input.read(cx).query().to_owned(),
                replacement: String::new(),
                filters: self.workspace_replace_filters(cx),
                options: ReplaceMatchOptions { search: self.content_search_options, preserve_case: false },
                preview_cancel: None,
                input,
                ticket,
                preview: None,
                loading: false,
                applying: false,
                cancelled: false,
                message: None,
                _subscriptions: subscriptions,
            });
        }
        if let Some(state) = &self.workspace_replace {
            if self
                .content_query
                .as_ref()
                .is_some_and(|input| !input.read(cx).query().is_empty())
            {
                window.focus(&state.input.read(cx).focus_handle(cx), cx);
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_workspace_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace_replace_applying() {
            self.cancel_workspace_replace(cx);
        } else if self.workspace_replace.is_some() {
            if self.content_search_inputs_composing(cx) || self
                .workspace_replace
                .as_ref()
                .is_some_and(|state| state.input.read(cx).composing())
            {
                return;
            }
            self.workspace_replace = None;
            self.next_workspace_replace_ticket();
            self.open_content_search_panel(window, cx);
            self.search_project_contents(cx);
        } else {
            self.open_workspace_replace(window, cx);
        }
        cx.notify();
    }

    fn cancel_workspace_replace(&mut self, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        if let Some(state) = self.workspace_replace.as_mut() {
            if state.applying {
                state.cancelled = true;
                state.message = Some(tr(locale, "Stopping before the next file"));
            }
        }
        cx.notify();
    }

    fn workspace_replace_input_changed(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.workspace_replace.as_ref() else {
            return;
        };
        let Some(query_input) = self.content_query.as_ref() else {
            return;
        };
        let query = query_input.read(cx).query().to_owned();
        let replacement = state.input.read(cx).query().to_owned();
        let filters = self.workspace_replace_filters(cx);
        let options = ReplaceMatchOptions { search: self.content_search_options, preserve_case: state.options.preserve_case };
        if query == state.query && replacement == state.replacement && filters == state.filters && options == state.options {
            cx.notify();
            return;
        }
        let ticket = self.next_workspace_replace_ticket();
        let state = self.workspace_replace.as_mut().unwrap();
        state.query = query;
        state.replacement = replacement;
        state.filters = filters;
        state.options = options;
        if let Some(cancel) = state.preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if state.applying {
            state.cancelled = true;
            state.message = Some(tr(
                self.settings_menu_locale,
                "Stopping before the next file",
            ));
        } else {
            state.ticket = ticket;
            state.preview = None;
            state.loading = false;
            state.message = None;
        }
        cx.notify();
    }

    fn replace_inputs_match(
        &self,
        state: &NativeWorkspaceReplace,
        plan: &WorkspaceReplacePreview,
        cx: &App,
    ) -> bool {
        !state.cancelled
            && !self.content_search_inputs_composing(cx)
            && plan.path_filters() == Some(&self.workspace_replace_filters(cx))
            && plan.match_options() == state.options
            && plan.match_options().search == self.content_search_options
            && self.content_search_scope == WorktreeContentScope::Current
            && self.model.root() == plan.root()
            && self.content_query.as_ref().is_some_and(|input| {
                let input = input.read(cx);
                !input.composing() && input.query() == plan.query()
            })
            && !state.input.read(cx).composing()
            && state.input.read(cx).query() == plan.replacement()
    }

    pub(super) fn request_workspace_replace_preview(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.workspace_replace.as_ref() else {
            return;
        };
        let Some(query_input) = self.content_query.as_ref() else {
            return;
        };
        if state.applying || state.input.read(cx).composing() || self.content_search_inputs_composing(cx) {
            return;
        }
        let query = query_input.read(cx).query().to_owned();
        let replacement = state.input.read(cx).query().to_owned();
        let filters = self.workspace_replace_filters(cx);
        let options = ReplaceMatchOptions { search: self.content_search_options, preserve_case: state.options.preserve_case };
        let ticket = self.next_workspace_replace_ticket();
        let state = self.workspace_replace.as_mut().unwrap();
        if let Some(cancel) = state.preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        state.filters = filters.clone();
        state.options = options;
        state.ticket = ticket;
        state.query = query.clone();
        state.replacement = replacement.clone();
        state.preview = None;
        state.message = None;
        state.cancelled = false;
        if query.is_empty() || (query == replacement && options == ReplaceMatchOptions::default()) {
            state.loading = false;
            state.message = Some(tr(
                self.settings_menu_locale,
                "Enter different search and replacement text",
            ));
            cx.notify();
            return;
        }
        state.loading = true;
        let cancellation = Arc::new(AtomicBool::new(false));
        state.preview_cancel = Some(cancellation.clone());
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    preview_workspace_replace_with_options(&root, &query, &replacement, options, &filters, &cancellation).map(Arc::new)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || !view
                        .workspace_replace
                        .as_ref()
                        .is_some_and(|state| state.ticket == ticket && state.loading)
                {
                    return;
                }
                let still_current = result.as_ref().is_ok_and(|plan| {
                    view.workspace_replace
                        .as_ref()
                        .is_some_and(|state| view.replace_inputs_match(state, plan, cx))
                });
                let state = view.workspace_replace.as_mut().unwrap();
                state.loading = false;
                state.preview_cancel = None;
                match result {
                    Ok(plan) if still_current => {
                        state.preview = Some(plan);
                    }
                    Ok(_) => {
                        state.message = Some(tr(
                            view.settings_menu_locale,
                            "Replacement preview changed; preview again",
                        ));
                    }
                    Err(error) => {
                        state.message = Some(format!(
                            "{}: {error}",
                            tr(view.settings_menu_locale, "Replacement preview failed")
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Both docked panes and the independent Editor have writable buffers.
    /// Refuse any affected dirty owner and all outstanding Save As / IME
    /// interactions before writing; repeated again immediately per file.
    fn workspace_replace_editor_guard(&self, paths: &[PathBuf], cx: &App) -> Result<(), String> {
        if self.worktree_busy
            || self.git_action_busy
            || self.mcp_workspace_create_busy
            || self.explorer_drop_busy
            || self.explorer_action.is_some()
            || self.editor_transfer_in_progress
        {
            return Err(tr(
                self.settings_menu_locale,
                "Finish current file or workspace operation first",
            ));
        }
        for entity in self.all_editor_owners() {
            let editor = entity.read(cx);
            if !editor.can_receive_tab(cx) {
                return Err(tr(
                    self.settings_menu_locale,
                    "Finish editor composition or Save As first",
                ));
            }
            for (instance, path) in editor.file_backed_tab_instances() {
                if affected_dirty_path(
                    paths,
                    &path,
                    editor.dirty_content_for_instance(instance).is_some(),
                ) {
                    return Err(format!(
                        "{}: {}",
                        tr(
                            self.settings_menu_locale,
                            "Save affected unsaved files first"
                        ),
                        path.display()
                    ));
                }
            }
        }
        Ok(())
    }

    fn workspace_replace_set_message(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(state) = self.workspace_replace.as_mut() {
            state.message = Some(message);
        }
        cx.notify();
    }

    fn confirm_workspace_replace(
        &mut self,
        ticket: u64,
        selection: ReplaceSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.workbench_shortcut_ready(window, cx)
            || self.right_sidebar_view != RightSidebarView::Search
        {
            return;
        }
        let Some(state) = self
            .workspace_replace
            .as_ref()
            .filter(|state| state.ticket == ticket && !state.loading && !state.applying)
        else {
            return;
        };
        let Some(plan) = state.preview.clone() else {
            return;
        };
        if !self.replace_inputs_match(state, &plan, cx) {
            return;
        }
        let Ok(items) = plan.selection(selection) else {
            return;
        };
        let paths: Vec<_> = items
            .iter()
            .filter_map(|item| plan.path_for(*item))
            .collect();
        if let Err(message) = self.workspace_replace_editor_guard(&paths, cx) {
            self.workspace_replace_set_message(message, cx);
            return;
        }
        let matches: usize = items.iter().map(|item| plan.match_count(*item)).sum();
        let file_count = items.len();
        let locale = self.settings_menu_locale;
        let owner = cx.entity().downgrade();
        let generation = self.workspace_generation;
        let root_label = plan.root().display().to_string();
        let filters = plan.path_filters().cloned().unwrap_or_default();
        let filter_summary = format!("{}: {}\n{}: {}\n{}: {}",
            tr(locale, "Files to include"), if filters.include.is_empty() { "*" } else { &filters.include },
            tr(locale, "Files to exclude"), if filters.exclude.is_empty() { "—" } else { &filters.exclude },
            tr(locale, "Search ignored files"), if filters.include_ignored { "Yes" } else { "No" });
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            let plan = plan.clone();
            let items = items.clone();
            dialog.title(tr(locale, "Apply workspace replacements?"))
                .width(px(480.0))
                .description(div().flex().flex_col().gap_2()
                    .child(format!("{}: {root_label}", tr(locale, "Current worktree")))
                    .child(div().text_xs().child(filter_summary.clone()))
                    .child(format!("{}: {file_count} · {}: {matches}", tr(locale, "Files"), tr(locale, "Matches")))
                    .child(tr(locale, "Only previewed matches will be replaced. Changed or dirty files are refused. Writes are atomic per file, not across the workspace.")))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Apply replacements"),
                    false,
                    std::rc::Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                        let _ = owner.update(cx, |view, cx| {
                            if view.workspace_generation == generation {
                                view.start_workspace_replace(ticket, plan.clone(), items.clone(), cx);
                            }
                        });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }

    fn replace_operation_current(
        &self,
        ticket: u64,
        generation: u64,
        plan: &Arc<WorkspaceReplacePreview>,
        cx: &App,
    ) -> bool {
        self.workspace_generation == generation
            && self.workspace_replace.as_ref().is_some_and(|state| {
                state.ticket == ticket
                    && state.applying
                    && state
                        .preview
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, plan))
                    && self.replace_inputs_match(state, plan, cx)
            })
    }

    fn start_workspace_replace(
        &mut self,
        ticket: u64,
        plan: Arc<WorkspaceReplacePreview>,
        items: Vec<ReplaceWorkItem>,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self
            .workspace_replace
            .as_ref()
            .filter(|state| state.ticket == ticket && !state.loading && !state.applying)
        else {
            return;
        };
        if !state
            .preview
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &plan))
            || !self.replace_inputs_match(state, &plan, cx)
        {
            return;
        }
        let paths: Vec<_> = items
            .iter()
            .filter_map(|item| plan.path_for(*item))
            .collect();
        if paths.len() != items.len() {
            return;
        }
        if let Err(message) = self.workspace_replace_editor_guard(&paths, cx) {
            self.workspace_replace_set_message(message, cx);
            return;
        }
        let generation = self.workspace_generation;
        let state = self.workspace_replace.as_mut().unwrap();
        state.applying = true;
        state.cancelled = false;
        state.message = Some(tr(
            self.settings_menu_locale,
            "Checking replacement preview",
        ));
        cx.spawn(async move |view, cx| {
            // Preflight every selected file before the first mutation. The
            // foreground callback still rechecks bytes and dirty editors.
            let preflight_plan = plan.clone();
            let preflight_items = items.clone();
            let preflight = cx
                .background_spawn(async move {
                    for item in preflight_items {
                        preflight_plan.validate_file(item).map_err(|error| {
                            format!(
                                "{}: {error}",
                                preflight_plan.path_for(item).unwrap_or_default().display()
                            )
                        })?;
                    }
                    Ok::<(), String>(())
                })
                .await;
            let mut changed = 0usize;
            let mut replaced = 0usize;
            let mut failure = preflight.err();
            let mut stopped = false;
            if failure.is_none() {
                let checked = view.update(cx, |view, cx| {
                    if !view.replace_operation_current(ticket, generation, &plan, cx) {
                        return Err(tr(view.settings_menu_locale, "Replacement cancelled"));
                    }
                    view.workspace_replace_editor_guard(&paths, cx)
                });
                match checked {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        failure = Some(error);
                    }
                    Err(_) => return,
                }
            }
            if failure.is_none() {
                for item in items {
                    // Yield between bounded atomic writes. GPUI actions can
                    // still edit/open a file, so recheck all owners per item.
                    cx.background_executor()
                        .timer(Duration::from_millis(1))
                        .await;
                    let step = view.update(cx, |view, cx| {
                        if !view.replace_operation_current(ticket, generation, &plan, cx) {
                            return None;
                        }
                        let path = plan.path_for(item)?;
                        if let Err(message) =
                            view.workspace_replace_editor_guard(std::slice::from_ref(&path), cx)
                        {
                            return Some(Err(message));
                        }
                        let outcome = match plan.apply_file(item) {
                            Ok(outcome) => outcome,
                            Err(error) => return Some(Err(format!("{}: {error}", path.display()))),
                        };
                        // Keep the exact existing tab instance. Reload only
                        // a still-clean editor while the same UI callback
                        // owns both the disk write and all mutable buffers.
                        let mut reload_error = None;
                        if outcome.changed {
                            for entity in view.all_editor_owners() {
                                let instances = entity.read(cx).file_backed_tab_instances();
                                for (instance, editor_path) in instances {
                                    if same_editor_path(&path, &editor_path) {
                                        if let Err(error) = entity.update(cx, |editor, cx| {
                                            editor.reload_file_instance(
                                                instance,
                                                &editor_path,
                                                None,
                                                None,
                                                cx,
                                            )
                                        }) {
                                            reload_error = Some(format!(
                                                "{}: {}: {error}",
                                                tr(
                                                    view.settings_menu_locale,
                                                    "File written but editor reload failed"
                                                ),
                                                editor_path.display()
                                            ));
                                        }
                                    }
                                }
                            }
                            if view
                                .model
                                .selected_path()
                                .is_some_and(|selected| same_editor_path(selected, &path))
                            {
                                view.model.reload_active();
                            }
                            view.sync_mixed_tabs(cx);
                        }
                        if let Some(state) = view.workspace_replace.as_mut() {
                            state.message = Some(format!(
                                "{}: {}",
                                tr(view.settings_menu_locale, "Applying replacements"),
                                path.display()
                            ));
                        }
                        cx.notify();
                        Some(Ok((outcome, reload_error)))
                    });
                    match step {
                        Ok(Some(Ok((outcome, reload_error)))) => {
                            changed += usize::from(outcome.changed);
                            replaced += outcome.matches_replaced;
                            if let Some(error) = reload_error {
                                failure = Some(error);
                                break;
                            }
                        }
                        Ok(Some(Err(error))) => {
                            failure = Some(error);
                            break;
                        }
                        Ok(None) => {
                            stopped = true;
                            break;
                        }
                        Err(_) => return,
                    }
                }
            }
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || !view
                        .workspace_replace
                        .as_ref()
                        .is_some_and(|state| state.ticket == ticket && state.applying)
                {
                    return;
                }
                let locale = view.settings_menu_locale;
                let detail = format!(
                    "{}: {changed} · {}: {replaced}",
                    tr(locale, "Files changed"),
                    tr(locale, "Matches replaced")
                );
                let message = match failure {
                    Some(error) => {
                        format!("{} — {detail}: {error}", tr(locale, "Replacement stopped"))
                    }
                    None if stopped => {
                        format!("{} — {detail}", tr(locale, "Replacement cancelled"))
                    }
                    None => format!("{} — {detail}", tr(locale, "Replacement finished")),
                };
                if let Some(state) = view.workspace_replace.as_mut() {
                    state.applying = false;
                    state.cancelled = false;
                    state.preview = None; // every result must be freshly previewed again
                    state.message = Some(message.clone());
                }
                view.model.set_status(message);
                if changed > 0 {
                    view.content_request = view.content_request.wrapping_add(1);
                    view.clear_content_search_matches();
                    view.content_loading = false;
                    view.clear_text_references(cx);
                    view.refresh_git(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_workspace_replace_toggle(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active = self.workspace_replace.is_some();
        let applying = self.workspace_replace_applying();
        icon_button(
            "workspace-replace-toggle",
            if active { UiIcon::ChevronDown } else { UiIcon::ChevronRight },
            tr(self.settings_menu_locale, if applying { "Stop replacements" } else if active { "Hide Replace" } else { "Replace in Files" }),
            active,
        ).compact().flex_shrink_0()
        .on_click(cx.listener(|view, _, window, cx| view.toggle_workspace_replace(window, cx)))
        .into_any_element()
    }

    pub(super) fn render_workspace_replace_panel(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(state) = self.workspace_replace.as_ref() else {
            return div().into_any_element();
        };
        let locale = self.settings_menu_locale;
        let ticket = state.ticket;
        let fresh = state
            .preview
            .as_ref()
            .is_some_and(|plan| self.replace_inputs_match(state, plan, cx));
        let actionable = fresh && !state.loading && !state.applying;
        let allow_all = actionable
            && state
                .preview
                .as_ref()
                .is_some_and(|plan| !plan.truncated && !plan.files.is_empty());
        let mut panel =
            div()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(state.input.clone())
                .child(native_git_compare_viewport::compare_toolbar_row("workspace-replace-modes", &["case", "word", "regex", "preserve"])
                    .flex().items_center().gap_1().min_w_0().flex_wrap()
                    .child(Button::new("replace-match-case").ghost().compact().label("Aa")
                        .selected(self.content_search_options.case_sensitive).disabled(state.applying)
                        .tooltip(tr(locale, "Match case"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.workspace_replace_applying() {
                                view.content_search_options.case_sensitive = !view.content_search_options.case_sensitive;
                                view.workspace_replace_input_changed(cx);
                            }
                        })))
                    .child(Button::new("replace-whole-word").ghost().compact().label("ab")
                        .selected(self.content_search_options.whole_word).disabled(state.applying)
                        .tooltip(tr(locale, "Match whole word"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.workspace_replace_applying() {
                                view.content_search_options.whole_word = !view.content_search_options.whole_word;
                                view.workspace_replace_input_changed(cx);
                            }
                        })))
                    .child(Button::new("replace-regex").ghost().compact().label(".*")
                        .selected(self.content_search_options.regex).disabled(state.applying)
                        .tooltip(tr(locale, "Use regular expression"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.workspace_replace_applying() {
                                view.content_search_options.regex = !view.content_search_options.regex;
                                view.workspace_replace_input_changed(cx);
                            }
                        })))
                    .child(Button::new("replace-preserve-case").ghost().compact().label("AB")
                        .selected(state.options.preserve_case).disabled(state.applying)
                        .tooltip(tr(locale, "Preserve case"))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if let Some(state) = view.workspace_replace.as_mut().filter(|state| !state.applying) {
                                state.options.preserve_case = !state.options.preserve_case;
                                // The preserve-case flag is in the state itself,
                                // so explicitly retire the immutable preview.
                                if let Some(cancel) = state.preview_cancel.take() { cancel.store(true, Ordering::Relaxed); }
                                state.preview = None;
                                state.loading = false;
                                state.message = None;
                            }
                            let ticket = view.next_workspace_replace_ticket();
                            if let Some(state) = view.workspace_replace.as_mut().filter(|state| !state.applying) { state.ticket = ticket; }
                            cx.notify();
                        }))))
                .child(div().flex().items_center().gap_1().min_w_0()
                    .child(Button::new("replace-search-ignored").ghost().compact().label(tr(locale, "Ignore"))
                        .selected(self.content_include_ignored)
                        .disabled(state.applying)
                        .tooltip(tr(locale, if self.content_include_ignored { "Ignore ignored files" } else { "Search ignored files" }))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.workspace_replace_applying() {
                                view.content_include_ignored = !view.content_include_ignored;
                                view.workspace_replace_input_changed(cx);
                            }
                        })))
                    .child(Button::new("replace-search-details").ghost().compact().label("…")
                        .selected(self.content_details_visible || self.content_search_has_path_filters(cx))
                        .disabled(state.applying)
                        .tooltip(tr(locale, if self.content_details_visible { "Hide details" } else { "Show details" }))
                        .on_click(cx.listener(|view, _, _, cx| {
                            if !view.content_search_inputs_composing(cx) && !view.workspace_replace_applying() {
                                view.content_details_visible = !view.content_details_visible;
                                cx.notify();
                            }
                        }))))
                .when(self.content_details_visible, |panel| panel.child(
                    div().flex().flex_col().min_w_0().gap_1()
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Files to include")))
                        .child(self.content_include_input.clone())
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Files to exclude")))
                        .child(self.content_exclude_input.clone())
                ))
                .child(
                    native_git_compare_viewport::compare_toolbar_row("workspace-replace-actions", &["preview", "all"])
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            native_components::action_button(
                                "workspace-replace-preview",
                                tr(locale, "Preview Replace"),
                                true,
                                false,
                            )
                            .disabled(state.loading || state.applying)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.request_workspace_replace_preview(cx)
                            })),
                        )
                        .child(
                            native_components::action_button(
                                "workspace-replace-all",
                                tr(locale, "Replace All"),
                                false,
                                true,
                            )
                            .disabled(!allow_all)
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.confirm_workspace_replace(
                                        ticket,
                                        ReplaceSelection::All,
                                        window,
                                        cx,
                                    )
                                },
                            )),
                        ),
                )
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                    locale,
                    "Current worktree · UTF-8 files up to 256 KiB",
                )))
                .when(state.loading, |panel| {
                    panel.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, "Preparing replacement preview")),
                    )
                })
                .when_some(state.message.clone(), |panel, message| {
                    panel.child(div().text_xs().child(tr_message(locale, &message)))
                });
        if let Some(plan) = state.preview.as_ref().filter(|_| fresh) {
            panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                "{}: {} · {}: {}",
                tr(locale, "Files"),
                plan.files.len(),
                tr(locale, "Matches"),
                plan.total_matches
            )));
            if plan.truncated {
                panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(
                    locale,
                    "Preview is incomplete. Replace All is disabled.",
                )));
            }
            let mut results = div()
                .id("workspace-replace-preview-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll();
            for (file_index, file) in plan.files.iter().enumerate() {
                let mut group =
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(BORDER))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().flex_1().min_w_0().text_xs().truncate().child(
                                    format!("{} ({})", file.relative.display(), file.matches.len()),
                                ))
                                .child(
                                    native_components::action_button(
                                        ("replace-file", file_index),
                                        tr(locale, "Replace in file"),
                                        false,
                                        true,
                                    )
                                    .disabled(!actionable || !file.complete)
                                    .on_click(cx.listener(
                                        move |view, _, window, cx| {
                                            view.confirm_workspace_replace(
                                                ticket,
                                                ReplaceSelection::File(file_index),
                                                window,
                                                cx,
                                            )
                                        },
                                    )),
                                ),
                        );
                for (index, matched) in file.matches.iter().enumerate() {
                    let hit = WorktreeContentMatch {
                        root: plan.root().to_path_buf(),
                        branch: None,
                        hit: matched.hit.clone(),
                    };
                    group = group.child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_1()
                            .bg(rgb(PANEL))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        native_components::compact_action(
                                            format!("replace-navigate-{file_index}-{index}"),
                                            format!("{}:{}", matched.hit.line, matched.hit.column),
                                            !self.workspace_replace_applying(),
                                        )
                                            .flex_1().min_w_0()
                                            .tooltip(tr(locale, "Open match in editor"))
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                if !view.workspace_replace_applying()
                                                    && view.workspace_replace.as_ref().is_some_and(
                                                        |state| {
                                                            state.ticket == ticket
                                                                && state
                                                                    .preview
                                                                    .as_ref()
                                                                    .is_some_and(|plan| {
                                                                        view.replace_inputs_match(
                                                                            state, plan, cx,
                                                                        )
                                                                    })
                                                        },
                                                    )
                                                {
                                                    view.open_checked_search_hit(&hit, window, cx);
                                                }
                                            })),
                                    )
                                    .child(
                                        native_components::action_button(
                                            format!("replace-match-{file_index}-{index}"),
                                            tr(locale, "Replace match"),
                                            false,
                                            true,
                                        )
                                        .disabled(!actionable)
                                        .on_click(
                                            cx.listener(move |view, _, window, cx| {
                                                view.confirm_workspace_replace(
                                                    ticket,
                                                    ReplaceSelection::Match {
                                                        file: file_index,
                                                        index,
                                                    },
                                                    window,
                                                    cx,
                                                )
                                            }),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .font_family("JetBrains Mono")
                                    .text_color(rgb(MUTED))
                                    .child(format!("- {}", matched.before)),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_xs()
                                    .font_family("JetBrains Mono")
                                    .child(format!("+ {}", matched.after)),
                            ),
                    );
                }
                results = results.child(group);
            }
            if plan.files.is_empty() {
                results = results.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(locale, "No results")),
                );
            }
            panel = panel.child(results);
        }
        panel.into_any_element()
    }
}
