use super::*;

impl Workbench {
    fn sidebar_layout_snapshot(&self) -> NativeSidebarLayout {
        NativeSidebarLayout {
            projects_collapsed: self.projects_sidebar_collapsed,
            context_visible: self.right_sidebar_visible,
            projects_width: self.projects_sidebar_width,
            context_width: self.right_sidebar_width,
            context_is_git: self.right_sidebar_view == RightSidebarView::Git,
            context_is_search: self.right_sidebar_view == RightSidebarView::Search,
            context_is_references: self.right_sidebar_view == RightSidebarView::References,
            context_is_pull_requests: self.right_sidebar_view == RightSidebarView::PullRequests,
            context_is_agent_context: self.right_sidebar_view == RightSidebarView::AgentContext,
            agents_as_list: self.sidebar_view_options.agents_as_list,
            git_changes_flat: self.git_sidebar_options.view == GitSidebarViewMode::Flat,
            git_changes_unified: self.git_sidebar_options.grouping == GitSidebarGroupMode::Unified,
            quick_open_include_ignored: self.quick_open_include_ignored,
        }
    }

    /// Persist on final drag or click, never on every mouse-move frame.
    /// While a write is in flight, the latest UI state is coalesced and
    /// saved after that write returns. All unrelated settings stay intact.
    pub(super) fn save_sidebar_layout(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_save_busy {
            return;
        }
        let next = self.sidebar_layout_snapshot();
        let expected = self.native_settings.sidebar_layout.clone();
        if next == expected {
            return;
        }
        let Some(store) = self.native_settings_store.clone() else {
            self.model
                .set_status("Native sidebar state cannot be persisted: no settings store");
            return;
        };
        self.sidebar_save_busy = true;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                store.compare_and_set_sidebar_layout(&expected, &next)
            }).await;
            view.update(cx, |view, cx| {
                view.sidebar_save_busy = false;
                match result {
                    Ok(settings) => {
                        view.native_settings.sidebar_layout = settings.sidebar_layout;
                        // A newer click/drag may have arrived during the write.
                        if view.sidebar_layout_snapshot() != view.native_settings.sidebar_layout {
                            view.save_sidebar_layout(cx);
                        }
                    }
                    Err(error) => view.model.set_status(format!(
                        "Native sidebar settings not saved: {error}; restart to reload another window's state"
                    )),
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    pub(super) fn install_native_settings(&mut self, settings: NativeSettings, cx: &mut Context<Self>) {
        if self.sidebar_resize_drag.is_none() && !self.sidebar_save_busy {
            self.projects_sidebar_collapsed = settings.sidebar_layout.projects_collapsed;
            self.projects_sidebar_width = settings.sidebar_layout.projects_width;
            self.sidebar_view_options.agents_as_list = settings.sidebar_layout.agents_as_list;
            self.git_sidebar_options.view = if settings.sidebar_layout.git_changes_flat {
                GitSidebarViewMode::Flat
            } else {
                GitSidebarViewMode::Tree
            };
            self.git_sidebar_options.grouping = if settings.sidebar_layout.git_changes_unified {
                GitSidebarGroupMode::Unified
            } else {
                GitSidebarGroupMode::ByArea
            };
            self.quick_open_include_ignored = settings.sidebar_layout.quick_open_include_ignored;
            self.right_sidebar_visible = settings.sidebar_layout.context_visible;
            self.right_sidebar_width = settings.sidebar_layout.context_width;
            self.right_sidebar_view = if settings.sidebar_layout.context_is_agent_context {
                RightSidebarView::AgentContext
            } else if settings.sidebar_layout.context_is_pull_requests {
                RightSidebarView::PullRequests
            } else if settings.sidebar_layout.context_is_references {
                RightSidebarView::References
            } else if settings.sidebar_layout.context_is_search {
                RightSidebarView::Search
            } else if settings.sidebar_layout.context_is_git {
                RightSidebarView::Git
            } else {
                RightSidebarView::Explorer
            };
        }
        let visibility = ExplorerVisibilityOptions {
            show_hidden: settings.explorer_show_hidden,
            show_ignored: settings.explorer_show_ignored,
        };
        if self.explorer_visibility != visibility {
            if let Some(tree) = &mut self.tree {
                if let Err(error) = tree.set_visibility_options(visibility) {
                    self.native_settings_error = Some(format!(
                        "Explorer could not apply Rust Host preferences: {error}"
                    ));
                    cx.notify();
                    return;
                }
            }
            self.explorer_visibility = visibility;
            self.explorer_multi_selection.clear();
            self.explorer_selection = None;
            self.explorer_context_menu = None;
            self.file_index = None;
            self.file_index_loading = false;
            self.file_index_request = self.file_index_request.wrapping_add(1);
            if !self
                .explorer_filter_input
                .read(cx)
                .query()
                .trim()
                .is_empty()
            {
                self.ensure_file_index(cx);
            }
            if self.quick_open.is_some() {
                self.ensure_quick_open_index(cx);
            }
        }
        if self.native_settings.auto_git_fetch_enabled != settings.auto_git_fetch_enabled
            || self.native_settings.auto_git_fetch_interval_minutes
                != settings.auto_git_fetch_interval_minutes
        {
            self.last_auto_git_fetch = Instant::now();
        }
        let tab_size = settings.editor_tab_size;
        self.terminals
            .set_scrollback_lines(settings.terminal_scrollback_lines as usize);
        self.native_settings = settings;
        self.native_settings_error = None;
        for editor in self.all_editor_owners() {
            editor.update(cx, |editor, cx| editor.set_tab_size(tab_size, cx));
        }
        cx.notify();
    }

    pub(super) fn change_native_setting(
        &mut self,
        path: &str,
        value: serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        self.change_shared_desktop_setting(path, value, cx);
    }
}
