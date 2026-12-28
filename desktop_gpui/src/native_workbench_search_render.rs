//! Workspace Search presentation. Workbench continues to own search and replace state.
use super::*;

impl Workbench {
    pub(super) fn render_content_search_panel(&self, search_generation: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.settings_menu_locale;
        let content_query = self.content_query.clone();
        let content_loading = self.content_loading;
        let content_search_all = self.content_search_scope == WorktreeContentScope::AllWorktrees;
        let content_worktrees_searched = self.content_worktrees_searched;
        let content_worktrees_skipped = self.content_worktrees_skipped;
        let content_results_total = self.content_matches.len();
        let content_no_results = content_results_total == 0
            && !content_loading
            && self.content_error.is_none()
            && !self.content_searched_query.is_empty();
        let content_results = Arc::clone(&self.content_matches);
        let content_status = if content_loading {
            if content_search_all {
                "Searching registered Git worktrees…".to_string()
            } else {
                "Searching current workspace text…".to_string()
            }
        } else if let Some(error) = &self.content_error {
            error.clone()
        } else if self.content_searched_query.is_empty() {
            tr(self.settings_menu_locale, "Search in files…")
        } else {
            format!(
                "{} match(es) · {} worktree(s){}{}",
                content_results_total,
                content_worktrees_searched,
                if self.content_truncated {
                    " · partial results"
                } else {
                    ""
                },
                if content_worktrees_skipped > 0 {
                    " · some worktrees skipped"
                } else {
                    ""
                },

            )
        };

        div().id("right-search-panel").flex_1().min_h_0().min_w_0()
            .flex().flex_col().overflow_hidden()
    .child(
        div()
            .id("right-search-header")
            .h(px(SECTION_HEADER_HEIGHT))
            .px_3()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(rgb(BORDER))
            .gap_1().flex_shrink_0().min_w_0()
            .child(div().flex_1().min_w_0().truncate().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(self.settings_menu_locale, "Search")))
            .child(icon_button("content-search-clear", UiIcon::Close, tr(self.settings_menu_locale, "Clear search results"), false)
                .disabled(self.workspace_replace.is_some())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_content_search_worker();
                    this.content_request = this.content_request.wrapping_add(1);
                    if let Some(input) = this.content_query.clone() {
                        input.update(cx, |input, cx| input.clear(cx));
                    }
                    this.content_include_input.update(cx, |input, cx| input.clear(cx));
                    this.content_exclude_input.update(cx, |input, cx| input.clear(cx));
                    this.content_input_snapshot = this.content_search_input_snapshot(cx);
                    this.clear_content_search_matches();
                    this.content_loading = false;
                    this.content_error = None;
                    this.content_truncated = false;
                    this.content_searched_query.clear();
                    this.content_worktrees_searched = 0;
                    this.content_worktrees_skipped = 0;
                    cx.notify();
                })))
            .child(icon_button("content-search-tree", if self.content_view_as_tree { UiIcon::List } else { UiIcon::Graph },
                tr(self.settings_menu_locale, if self.content_view_as_tree { "View as list" } else { "View as tree" }), self.content_view_as_tree)
                .disabled(self.workspace_replace.is_some())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.content_view_as_tree = !this.content_view_as_tree;
                    this.content_results_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                    cx.notify();
                })))
            .child(icon_button("content-search-refresh", UiIcon::Refresh, tr(self.settings_menu_locale, "Refresh"), content_loading)
                .disabled(content_loading || self.workspace_replace.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.search_project_contents(cx)))),
    )
    .child(
        div()
            .id("content-search-panel")
            .min_w_0()
            .overflow_hidden()
            .key_context("AleraGpuiSearch")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px_3()
            .py_1()
            .child(if let Some(input) = content_query {
                div()
                    .flex_1()
                    .min_h_0()
                    .mt_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(self.render_workspace_replace_toggle(cx))
                        .child(div().flex_1().min_w_0().child(input))
                        .child(icon_button("content-search-run", UiIcon::Search, tr(locale, "Search selected content scope (Ctrl/Cmd+Enter)"), content_loading)
                            .when(self.workspace_replace.is_some(), |button| button.hidden())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search_project_contents(cx);
                            }))))
                    .child(if self.workspace_replace.is_some() {
                        self.render_workspace_replace_panel(cx)
                    } else {
                        div().flex_1().min_h_0().flex().flex_col().gap_1()
                    .child(div().flex().items_center().gap_1().min_w_0()
                        .child(Button::new("content-search-match-case").ghost().compact().label("Aa")
                            .selected(self.content_search_options.case_sensitive).tooltip(tr(self.settings_menu_locale, "Match case"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.content_search_options.case_sensitive = !this.content_search_options.case_sensitive;
                                this.refresh_content_search_options(cx);
                            })))
                        .child(Button::new("content-search-whole-word").ghost().compact().label("ab")
                            .selected(self.content_search_options.whole_word).tooltip(tr(self.settings_menu_locale, "Match whole word"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.content_search_options.whole_word = !this.content_search_options.whole_word;
                                this.refresh_content_search_options(cx);
                            })))
                        .child(Button::new("content-search-regex").ghost().compact().label(".*")
                            .selected(self.content_search_options.regex).tooltip(tr(self.settings_menu_locale, "Use regular expression"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.content_search_options.regex = !this.content_search_options.regex;
                                this.refresh_content_search_options(cx);
                            })))
                        .child(div().flex_1())
                        .child(Button::new("content-search-ignored").ghost().compact().label(tr(locale, "Ignore"))
                            .selected(self.content_include_ignored)
                            .tooltip(tr(self.settings_menu_locale, if self.content_include_ignored { "Ignore ignored files" } else { "Search ignored files" }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.content_include_ignored = !this.content_include_ignored;
                                this.refresh_content_search_options(cx);
                            })))
                        .child(Button::new("content-search-details").ghost().compact().label("…")
                            .selected(self.content_details_visible || self.content_search_has_path_filters(cx))
                            .tooltip(tr(self.settings_menu_locale, if self.content_details_visible { "Hide details" } else { "Show details" }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.content_details_visible = !this.content_details_visible;
                                cx.notify();
                            })))
                        .child(icon_button("content-search-collapse-all", if self.content_collapsed_files.is_empty() && (!self.content_view_as_tree || self.content_collapsed_dirs.is_empty()) { UiIcon::CollapseAll } else { UiIcon::ExpandAll },
                            tr(self.settings_menu_locale, if self.content_collapsed_files.is_empty() && (!self.content_view_as_tree || self.content_collapsed_dirs.is_empty()) { "Collapse All" } else { "Expand All" }), false)
                            .disabled(content_results_total == 0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.content_collapsed_files.is_empty() && (!this.content_view_as_tree || this.content_collapsed_dirs.is_empty()) {
                                    this.content_collapsed_files = this.content_matches.iter().map(content_file_key).collect();
                                    if this.content_view_as_tree {
                                        this.content_collapsed_dirs = content_directory_keys(&this.content_matches, this.content_search_scope == WorktreeContentScope::AllWorktrees);
                                    }
                                } else {
                                    this.content_collapsed_files.clear();
                                    this.content_collapsed_dirs.clear();
                                }
                                this.content_results_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                                cx.notify();
                            }))))
                    .when(self.content_details_visible, |panel| panel.child(
                        div().flex().flex_col().min_w_0().gap_1()
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(self.settings_menu_locale, "Files to include")))
                            .child(self.content_include_input.clone())
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(self.settings_menu_locale, "Files to exclude")))
                            .child(self.content_exclude_input.clone())
                    ))
                    .child(
                        ButtonGroup::new("content-search-scope")
                            .small()
                            .outline()
                            .child(Button::new("content-scope-current").label(tr(self.settings_menu_locale, "Current worktree")).selected(!content_search_all))
                            .child(Button::new("content-scope-all-worktrees").label(tr(self.settings_menu_locale, "All Git worktrees")).selected(content_search_all))
                            .on_click(cx.listener(|this, selected: &Vec<usize>, _, cx| {
                                let next = match selected.as_slice() {
                                    [0] => WorktreeContentScope::Current,
                                    [1] => WorktreeContentScope::AllWorktrees,
                                    _ => return,
                                };
                                if this.workspace_replace.is_none() && this.content_search_scope != next {
                                    this.content_search_scope = next;
                                    this.search_project_contents(cx);
                                }
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr_message(locale, &content_status)),
                    )
                    .child(
                        div()
                            .id("content-search-results")
                            .flex_1().min_h_0().flex().flex_col()
                            .when(content_results_total > 0, |results| {
                                results.child(self.render_grouped_content_results(content_results, search_generation, content_search_all, cx))
                            })
                            .when(content_no_results, |results| results.child(
                                div()
                                    .px_2()
                                    .py_3()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "No matching lines in the selected worktree scope")),
                            )),
                    ).into_any_element()
                    })
            } else {
                div().h(px(0.0))
            }),
    )
    }
}
