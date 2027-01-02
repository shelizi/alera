//! In-app read-only GitHub Pull Request details view with grouped checks and branch compare.
use super::*;
use alera_gpui_desktop::pull_request_monitor::{
    self as monitor, CheckGroup, MergeMethod, MergeableState, PullRequestChangedFile,
    PullRequestCheck, PullRequestDetails, ReviewDecision,
};

#[derive(Clone, Copy)]
enum ReviewMutation {
    Draft(bool),
    Merge(MergeMethod),
    Close,
}

fn check_group_color(group: CheckGroup) -> u32 {
    match group {
        CheckGroup::Failing => 0xe66b6b,
        CheckGroup::InProgress => AGENT_WAITING,
        CheckGroup::Successful => AGENT_DONE,
    }
}

fn review_decision_color(decision: ReviewDecision) -> u32 {
    match decision {
        ReviewDecision::Approved => AGENT_DONE,
        ReviewDecision::ChangesRequested => 0xe66b6b,
        ReviewDecision::ReviewRequired => AGENT_WAITING,
    }
}

impl Workbench {
    pub(super) fn open_pull_request_detail(&mut self, number: u64, cx: &mut Context<Self>) {
        self.reset_pull_request_list_for_workspace();
        let switching = self.pull_request_ui.selected_number != Some(number);
        self.pull_request_ui.selected_number = Some(number);
        if switching {
            self.pull_request_ui.detail = None;
            self.pull_request_ui.collapsed_check_groups.clear();
            self.pull_request_ui.comments.clear();
            self.pull_request_ui.comments_error = None;
            self.pull_request_ui.comments_loaded = false;
            self.pull_request_ui.action_busy = false;
            self.pull_request_ui.action_request =
                self.pull_request_ui.action_request.wrapping_add(1);
            self.pull_request_ui.action_error = None;
            self.pull_request_ui.comment_composing = false;
            self.pull_request_ui.comment_input = None;
            self.pull_request_ui.editing = false;
            self.pull_request_ui.edit_title_input = None;
            self.pull_request_ui.edit_base_input = None;
        }
        self.pull_request_ui.detail_error = None;
        self.pull_request_ui.detail_loading = true;
        self.pull_request_ui.detail_request =
            self.pull_request_ui.detail_request.wrapping_add(1);
        let request = self.pull_request_ui.detail_request;
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        self.refresh_pull_request_comments(number, cx);
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { monitor::fetch_pull_request_details(&root, number) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.pull_request_ui.detail_request != request
                    || view.pull_request_ui.selected_number != Some(number)
                {
                    return;
                }
                view.pull_request_ui.detail_loading = false;
                match result {
                    Ok(details) => {
                        view.pull_request_ui.detail = Some(details);
                        view.pull_request_ui.detail_error = None;
                    }
                    Err(error) => {
                        view.pull_request_ui.detail = None;
                        view.pull_request_ui.detail_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn close_pull_request_detail(&mut self, cx: &mut Context<Self>) {
        self.pull_request_ui.selected_number = None;
        self.pull_request_ui.detail_loading = false;
        self.pull_request_ui.detail_request =
            self.pull_request_ui.detail_request.wrapping_add(1);
        self.pull_request_ui.detail = None;
        self.pull_request_ui.detail_error = None;
        self.pull_request_ui.collapsed_check_groups.clear();
        self.pull_request_ui.comments_loading = false;
        self.pull_request_ui.comments_request =
            self.pull_request_ui.comments_request.wrapping_add(1);
        self.pull_request_ui.comments.clear();
        self.pull_request_ui.comments_error = None;
        self.pull_request_ui.comments_loaded = false;
        self.pull_request_ui.action_busy = false;
        self.pull_request_ui.action_request =
            self.pull_request_ui.action_request.wrapping_add(1);
        self.pull_request_ui.action_error = None;
        self.pull_request_ui.comment_composing = false;
        self.pull_request_ui.comment_input = None;
        self.pull_request_ui.editing = false;
        self.pull_request_ui.edit_title_input = None;
        self.pull_request_ui.edit_base_input = None;
        cx.notify();
    }

    fn toggle_check_group(&mut self, group: CheckGroup, cx: &mut Context<Self>) {
        if !self.pull_request_ui.collapsed_check_groups.remove(&group) {
            self.pull_request_ui.collapsed_check_groups.insert(group);
        }
        cx.notify();
    }

    fn compare_pull_request_branches(
        &mut self,
        base: String,
        head: String,
        beside: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.start_branch_range_tab(base, head, None, None, cx) {
            return;
        }
        if beside {
            if let Some(instance) = self.active_branch_range_tab {
                let identity = WorkbenchTabIdentity::GitBranchCompare(instance);
                self.move_non_editor_tab_beside(&identity, cx);
            }
        }
    }

    pub(super) fn render_pull_request_detail_panel(
        &mut self,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        self.reset_pull_request_list_for_workspace();
        let locale = self.settings_menu_locale;
        let number = self.pull_request_ui.selected_number.unwrap_or(0);
        let loading = self.pull_request_ui.detail_loading;
        let error = self.pull_request_ui.detail_error.clone();
        let detail = self.pull_request_ui.detail.clone();
        let collapsed = self.pull_request_ui.collapsed_check_groups.clone();
        let fallback_url = detail
            .as_ref()
            .map(|item| item.url.clone())
            .or_else(|| {
                self.pull_request_ui
                    .list_items
                    .iter()
                    .find(|item| item.number == number)
                    .map(|item| item.url.clone())
            })
            .or_else(|| self.review_browser_url.clone());

        div()
            .id("right-pr-detail-panel")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .h(px(SECTION_HEADER_HEIGHT))
                    .px_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        icon_button(
                            "pr-detail-back",
                            UiIcon::ChevronLeft,
                            tr(locale, "Back"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_pull_request_detail(cx);
                        })),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("#{number}")),
                    )
                    .child(
                        icon_button(
                            "pr-detail-refresh",
                            UiIcon::Refresh,
                            tr(locale, "Refresh"),
                            loading,
                        )
                        .disabled(loading || number == 0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_pull_request_detail(number, cx);
                        })),
                    ),
            )
            .child(
                div()
                    .id("pr-detail-scroll")
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when(loading && detail.is_none(), |body| {
                        body.child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "Loading pull request details...")),
                        )
                    })
                    .when_some(error, |body, message| {
                        let open_url = fallback_url.clone();
                        body.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &message)))
                                .when_some(open_url, |box_div, url| {
                                    box_div.child(
                                        native_components::action_button(
                                            "pr-detail-error-open-browser",
                                            tr(locale, "Open In Browser"),
                                            true,
                                            false,
                                        )
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.open_url(&url);
                                        })),
                                    )
                                }),
                        )
                    })
                    .when_some(detail, |body, details| {
                        body.child(self.render_pr_detail_content(details, &collapsed, cx))
                    }),
            )
            .into_any_element()
    }

    fn start_editing_pull_request(
        &mut self,
        title: String,
        base_branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pull_request_ui.action_busy {
            return;
        }
        let locale = self.settings_menu_locale;
        let title_input = cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Title"), cx));
        title_input.update(cx, |input, cx| {
            let _ = input.set_query(&title, cx);
        });
        cx.observe(&title_input, |_: &mut Workbench, _, cx| cx.notify())
            .detach();
        let base_input = cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Base Branch"), cx));
        base_input.update(cx, |input, cx| {
            let _ = input.set_query(&base_branch, cx);
        });
        cx.observe(&base_input, |_: &mut Workbench, _, cx| cx.notify())
            .detach();
        self.pull_request_ui.editing = true;
        self.pull_request_ui.action_error = None;
        self.pull_request_ui.edit_title_input = Some(title_input.clone());
        self.pull_request_ui.edit_base_input = Some(base_input);
        window.focus(&title_input.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    fn cancel_editing_pull_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pull_request_ui.action_busy {
            return;
        }
        for input in [
            self.pull_request_ui.edit_title_input.clone(),
            self.pull_request_ui.edit_base_input.clone(),
        ]
        .into_iter()
        .flatten()
        {
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return;
            }
        }
        self.pull_request_ui.editing = false;
        self.pull_request_ui.action_error = None;
        self.pull_request_ui.edit_title_input = None;
        self.pull_request_ui.edit_base_input = None;
        cx.notify();
    }

    fn save_pull_request_edit(
        &mut self,
        number: u64,
        original_title: String,
        original_base: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pull_request_ui.action_busy {
            return;
        }
        let (Some(title_input), Some(base_input)) = (
            self.pull_request_ui.edit_title_input.clone(),
            self.pull_request_ui.edit_base_input.clone(),
        ) else {
            return;
        };
        for input in [&title_input, &base_input] {
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return;
            }
        }
        let next_title = title_input.read(cx).query().trim().to_owned();
        let next_base = base_input.read(cx).query().trim().to_owned();
        let title_update = (next_title != original_title).then_some(next_title);
        let base_update = (next_base != original_base).then_some(next_base);
        if title_update.is_none() && base_update.is_none() {
            self.pull_request_ui.editing = false;
            self.pull_request_ui.edit_title_input = None;
            self.pull_request_ui.edit_base_input = None;
            self.pull_request_ui.action_error = None;
            self.model
                .set_info_status(tr(self.settings_menu_locale, "No changes to save."));
            cx.notify();
            return;
        }
        if let Err(error) = monitor::build_edit_args(
            "owner/repo",
            number,
            title_update.as_deref(),
            base_update.as_deref(),
        ) {
            self.pull_request_ui.action_error = Some(error.to_owned());
            cx.notify();
            return;
        }
        self.pull_request_ui.action_busy = true;
        self.pull_request_ui.action_error = None;
        self.pull_request_ui.action_request =
            self.pull_request_ui.action_request.wrapping_add(1);
        let request = self.pull_request_ui.action_request;
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    monitor::edit_pull_request(
                        &root,
                        number,
                        title_update.as_deref(),
                        base_update.as_deref(),
                    )
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.pull_request_ui.action_request != request
                    || view.pull_request_ui.selected_number != Some(number)
                {
                    return;
                }
                view.pull_request_ui.action_busy = false;
                match result {
                    Ok(()) => {
                        view.pull_request_ui.editing = false;
                        view.pull_request_ui.edit_title_input = None;
                        view.pull_request_ui.edit_base_input = None;
                        view.pull_request_ui.action_error = None;
                        view.model.set_success_status(tr(
                            view.settings_menu_locale,
                            "Pull request updated.",
                        ));
                        view.open_pull_request_detail(number, cx);
                        view.refresh_pull_request_list(true, cx);
                    }
                    Err(error) => {
                        view.pull_request_ui.action_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_pull_request_mutation(
        &mut self,
        number: u64,
        mutation: ReviewMutation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pull_request_ui.action_busy || window.has_active_dialog(cx) {
            return;
        }
        let locale = self.settings_menu_locale;
        let (label, message) = match mutation {
            ReviewMutation::Draft(true) => (
                tr(locale, "Convert To Draft"),
                tr(locale, "This will convert the pull request to draft on GitHub."),
            ),
            ReviewMutation::Draft(false) => (
                tr(locale, "Mark Ready For Review"),
                tr(locale, "This will mark the pull request as ready for review on GitHub."),
            ),
            ReviewMutation::Merge(method) => (
                tr(locale, method.label()),
                tr(locale, "This will merge the pull request on GitHub."),
            ),
            ReviewMutation::Close => (
                tr(locale, "Close Pull Request"),
                tr(locale, "This will close the pull request without merging it."),
            ),
        };
        let title = format!("{label} PR #{number}?");
        let owner = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let confirm_owner = owner.clone();
            dialog
                .title(title.clone())
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .child(div().p_2().text_xs().text_color(rgb(MUTED)).child(message.clone()))
                .child(
                    div()
                        .p_2()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .child(
                            native_components::action_button(
                                "pr-mutation-confirm-cancel",
                                tr(locale, "Cancel"),
                                false,
                                false,
                            )
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                        )
                        .child(
                            native_components::action_button(
                                "pr-mutation-confirm-ok",
                                label.clone(),
                                true,
                                false,
                            )
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let _ = confirm_owner.update(cx, |view, cx| {
                                    view.apply_pull_request_mutation(number, mutation, cx);
                                });
                            }),
                        ),
                )
        });
    }

    fn apply_pull_request_mutation(
        &mut self,
        number: u64,
        mutation: ReviewMutation,
        cx: &mut Context<Self>,
    ) {
        if self.pull_request_ui.action_busy
            || self.pull_request_ui.selected_number != Some(number)
        {
            return;
        }
        self.pull_request_ui.action_busy = true;
        self.pull_request_ui.action_error = None;
        self.pull_request_ui.action_request =
            self.pull_request_ui.action_request.wrapping_add(1);
        let request = self.pull_request_ui.action_request;
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        let success_key = match mutation {
            ReviewMutation::Draft(_) => "Draft status updated.",
            ReviewMutation::Merge(_) => "Pull request merged.",
            ReviewMutation::Close => "Pull request closed.",
        };
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    match mutation {
                        ReviewMutation::Draft(make_draft) => {
                            monitor::set_pull_request_draft(&root, number, make_draft)
                        }
                        ReviewMutation::Merge(method) => {
                            monitor::merge_pull_request(&root, number, method)
                        }
                        ReviewMutation::Close => monitor::close_pull_request(&root, number),
                    }
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.pull_request_ui.action_request != request
                    || view.pull_request_ui.selected_number != Some(number)
                {
                    return;
                }
                view.pull_request_ui.action_busy = false;
                match result {
                    Ok(()) => {
                        view.pull_request_ui.action_error = None;
                        view.model
                            .set_success_status(tr(view.settings_menu_locale, success_key));
                        view.open_pull_request_detail(number, cx);
                        view.refresh_pull_request_list(true, cx);
                    }
                    Err(error) => {
                        view.pull_request_ui.action_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn render_pr_detail_content(
        &mut self,
        details: PullRequestDetails,
        collapsed: &std::collections::BTreeSet<CheckGroup>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state_color = pr_state_color(details.state);
        let is_open = !matches!(
            details.state,
            alera_gpui_desktop::pull_request_monitor::State::Merged
                | alera_gpui_desktop::pull_request_monitor::State::Closed
        );
        let number = details.number;
        let make_draft = !details.is_draft;
        let action_busy = self.pull_request_ui.action_busy;
        let detail_loading = self.pull_request_ui.detail_loading;
        let action_error = self
            .pull_request_ui
            .action_error
            .clone()
            .filter(|_| !self.pull_request_ui.comment_composing);
        let editing = self.pull_request_ui.editing;
        let edit_title_input = editing
            .then(|| self.pull_request_ui.edit_title_input.clone())
            .flatten();
        let edit_base_input = editing
            .then(|| self.pull_request_ui.edit_base_input.clone())
            .flatten();
        let original_title = details.title.clone();
        let original_base = details.base_ref.clone();
        let branch_line = format!(
            "{} · {} -> {}{}",
            details.author,
            details.head_ref,
            details.base_ref,
            if details.head_is_same_repo {
                ""
            } else {
                " (fork)"
            }
        );
        let open_url = details.url.clone();
        let copy_url = details.url.clone();
        let stats_line = format!(
            "+{} -{} · {} {}",
            details.additions,
            details.deletions,
            details.changed_files,
            tr(locale, "Files changed")
        );
        let shown_files = details.files.len() as u64;
        let files_truncated = details.changed_files > shown_files;
        let files_heading = if details.files.is_empty() {
            tr(locale, "Files changed").to_owned()
        } else if files_truncated {
            format!(
                "{} ({shown_files} / {})",
                tr(locale, "Files changed"),
                details.changed_files
            )
        } else {
            format!(
                "{} ({})",
                tr(locale, "Files changed"),
                details.changed_files.max(shown_files)
            )
        };
        let files_truncated_note = files_truncated.then(|| {
            tr(locale, "Showing first {shown} of {total} changed files.")
                .replace("{shown}", &shown_files.to_string())
                .replace("{total}", &details.changed_files.to_string())
        });
        let checks_heading = if details.checks.is_empty() {
            tr(locale, "Checks").to_owned()
        } else {
            format!("{} ({})", tr(locale, "Checks"), details.checks.len())
        };

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(state_color))
                                    .child(tr(locale, details.state.label())),
                            )
                            .when_some(details.review_decision, |row, decision| {
                                row.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(review_decision_color(decision)))
                                        .child(tr(locale, decision.label())),
                                )
                            })
                            .when(
                                is_open && details.mergeable == MergeableState::Conflicting,
                                |row| {
                                    row.child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(0xe66b6b))
                                            .child(tr(locale, "Conflicting")),
                                    )
                                },
                            )
                            .when(is_open && !editing, |row| {
                                let edit_title = original_title.clone();
                                let edit_base = original_base.clone();
                                row.child(div().flex_1()).child(
                                    icon_button(
                                        "pr-detail-edit",
                                        UiIcon::Edit,
                                        tr(locale, "Edit Pull Request"),
                                        false,
                                    )
                                    .disabled(action_busy || detail_loading)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_editing_pull_request(
                                            edit_title.clone(),
                                            edit_base.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                                )
                            }),
                    )
                    .when(!editing, |col| {
                        col.child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(TEXT))
                                .child(details.title.clone()),
                        )
                    })
                    .when(editing, |col| {
                        let save_title = original_title.clone();
                        let save_base = original_base.clone();
                        col.child(
                            div()
                                .id("pr-detail-edit-form")
                                .p_2()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .rounded_md()
                                .bg(rgb(PANEL))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .when_some(edit_title_input, |form, input| {
                                    form.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(MUTED))
                                                    .child(tr(locale, "Title")),
                                            )
                                            .child(div().id("pr-edit-title").child(input)),
                                    )
                                })
                                .when_some(edit_base_input, |form, input| {
                                    form.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(MUTED))
                                                    .child(tr(locale, "Base Branch")),
                                            )
                                            .child(div().id("pr-edit-base").child(input)),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .gap_1()
                                        .child(
                                            native_components::action_button(
                                                "pr-edit-cancel",
                                                tr(locale, "Cancel"),
                                                false,
                                                false,
                                            )
                                            .disabled(action_busy)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cancel_editing_pull_request(window, cx);
                                            })),
                                        )
                                        .child(
                                            native_components::action_button(
                                                "pr-edit-save",
                                                tr(locale, "Save"),
                                                true,
                                                false,
                                            )
                                            .disabled(action_busy)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.save_pull_request_edit(
                                                    number,
                                                    save_title.clone(),
                                                    save_base.clone(),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                        ),
                                ),
                        )
                    })
                    .child(div().text_xs().text_color(rgb(MUTED)).child(branch_line))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(stats_line)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(
                        native_components::action_button(
                            "pr-detail-open-browser",
                            tr(locale, "Open In Browser"),
                            true,
                            false,
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.open_url(&open_url);
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "pr-detail-copy-link",
                            tr(locale, "Copy Link"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_url.clone()));
                            this.model.set_success_status(tr(this.settings_menu_locale, "Copied"));
                            cx.notify();
                        })),
                    )
                    .when(is_open, |row| {
                        let label = tr(
                            locale,
                            if make_draft {
                                "Convert To Draft"
                            } else {
                                "Mark Ready For Review"
                            },
                        );
                        row.child(
                            native_components::action_button(
                                "pr-detail-draft-toggle",
                                label.clone(),
                                false,
                                false,
                            )
                            .disabled(action_busy || detail_loading)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_pull_request_mutation(
                                    number,
                                    ReviewMutation::Draft(make_draft),
                                    window,
                                    cx,
                                );
                            })),
                        )
                    })
                    .when(is_open, |row| {
                        row.child(
                            native_components::action_button(
                                "pr-detail-close",
                                tr(locale, "Close Pull Request"),
                                false,
                                false,
                            )
                            .disabled(action_busy || detail_loading)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_pull_request_mutation(
                                    number,
                                    ReviewMutation::Close,
                                    window,
                                    cx,
                                );
                            })),
                        )
                    })
                    .when_some(details.compare_refs.clone(), |row, (base, head)| {
                        let base_beside = base.clone();
                        let head_beside = head.clone();
                        row.child(
                            native_components::action_button(
                                "pr-detail-compare",
                                tr(locale, "Compare Branches"),
                                false,
                                false,
                            )
                            .on_click(cx.listener(
                                move |this, event: &gpui::ClickEvent, _, cx| {
                                    let beside = Self::is_open_beside_modifier(&event.modifiers());
                                    this.compare_pull_request_branches(
                                        base.clone(),
                                        head.clone(),
                                        beside,
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            icon_button(
                                "pr-detail-compare-beside",
                                UiIcon::PanelRight,
                                tr(locale, "Open in Other Pane"),
                                false,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.compare_pull_request_branches(
                                    base_beside.clone(),
                                    head_beside.clone(),
                                    true,
                                    cx,
                                );
                            })),
                        )
                    }),
            )
            .when(is_open && !details.is_draft, |col| {
                let conflicting = details.mergeable == MergeableState::Conflicting;
                col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .children(MergeMethod::ALL.into_iter().map(|method| {
                                    let id = match method {
                                        MergeMethod::MergeCommit => "pr-detail-merge-commit",
                                        MergeMethod::Squash => "pr-detail-merge-squash",
                                        MergeMethod::Rebase => "pr-detail-merge-rebase",
                                    };
                                    native_components::action_button(
                                        id,
                                        tr(locale, method.label()),
                                        false,
                                        false,
                                    )
                                    .disabled(action_busy || detail_loading || conflicting)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.confirm_pull_request_mutation(
                                            number,
                                            ReviewMutation::Merge(method),
                                            window,
                                            cx,
                                        );
                                    }))
                                })),
                        )
                        .when(conflicting, |section| {
                            section.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0xe66b6b))
                                    .child(tr(locale, "Resolve merge conflicts before merging.")),
                            )
                        }),
                )
            })
            .when_some(action_error, |col, message| {
                col.child(div().text_xs().text_color(rgb(0xe66b6b)).child(tr_message(locale, &message)))
            })
            .when_some(details.compare_hint, |col, hint| {
                col.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, hint)))
            })
            .when(!details.body.is_empty(), |col| {
                col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "Description")),
                        )
                        .child(
                            div()
                                .p_2()
                                .border_1()
                                .border_color(rgb(BORDER))
                                .rounded_md()
                                .bg(rgb(PANEL))
                                .text_xs()
                                .text_color(rgb(TEXT))
                                .child(self.markdown_long_text(
                                    format!("pr-description:{}#{number}", details.repository),
                                    &details.body,
                                    cx,
                                )),
                        ),
                )
            })
            .when(!details.files.is_empty(), |col| {
                col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(MUTED))
                                .child(files_heading),
                        )
                        .child(self.render_pr_changed_files(&details.files, cx))
                        .when_some(files_truncated_note, |section, note| {
                            section.child(
                                div().text_xs().text_color(rgb(MUTED)).child(note),
                            )
                        }),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(MUTED))
                            .child(checks_heading),
                    )
                    .child(self.render_pr_checks(&details.checks, collapsed, cx)),
            )
            .child(self.render_pr_comments_section(cx))
            .into_any_element()
    }

    fn render_pr_changed_files(
        &self,
        files: &[PullRequestChangedFile],
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let mut container = div().flex().flex_col().gap_1();
        for (index, file) in files.iter().enumerate() {
            let status_color = match file.change_type {
                "A" => AGENT_DONE,
                "D" => 0xe66b6b,
                "R" | "C" => AGENT_WAITING,
                _ => MUTED,
            };
            let path = file.path.clone();
            let stats = format!("+{} -{}", file.additions, file.deletions);
            let mut row = div()
                .id(("pr-changed-file", index))
                .px_2()
                .py_1()
                .border_1()
                .border_color(rgb(BORDER))
                .rounded_sm()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(status_color))
                        .child(file.change_type),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(TEXT))
                        .child(path.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(stats),
                );
            if file.local_available {
                let relative = path;
                row = row.cursor_pointer().on_click(cx.listener(
                    move |this, event: &gpui::ClickEvent, window, cx| {
                        let beside = Self::is_open_beside_modifier(&event.modifiers());
                        this.open_pull_request_comment_location(
                            relative.clone(),
                            None,
                            beside,
                            window,
                            cx,
                        );
                    },
                ));
            }
            container = container.child(row);
        }
        container.into_any_element()
    }

    fn render_pr_checks(
        &self,
        checks: &[PullRequestCheck],
        collapsed: &std::collections::BTreeSet<CheckGroup>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        if checks.is_empty() {
            return div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(tr(locale, "No checks reported"))
                .into_any_element();
        }
        let mut container = div().flex().flex_col().gap_1();
        for group in CheckGroup::ALL {
            let group_checks: Vec<_> = checks.iter().filter(|check| check.group == group).collect();
            if group_checks.is_empty() {
                continue;
            }
            let is_collapsed = collapsed.contains(&group);
            let group_color = check_group_color(group);
            let chevron = if is_collapsed {
                UiIcon::ChevronRight
            } else {
                UiIcon::ChevronDown
            };
            let group_id = match group {
                CheckGroup::Failing => "pr-checks-group-failing",
                CheckGroup::InProgress => "pr-checks-group-in-progress",
                CheckGroup::Successful => "pr-checks-group-successful",
            };
            let header = div()
                .id(group_id)
                .px_1()
                .py_1()
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(icon(chevron, 14., MUTED))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(format!("{} ({})", tr(locale, group.label()), group_checks.len())),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_check_group(group, cx);
                }));
            container = container.child(header);
            if is_collapsed {
                continue;
            }
            for (index, check) in group_checks.into_iter().enumerate() {
                let row_id = (group_id, index);
                let check_url = check.url.clone();
                let clickable = check_url.is_some();
                let name = check.name.clone();
                let status = tr(locale, check.status_label);
                let tooltip = if clickable {
                    format!("{name} ({status})\n{}", tr(locale, "Open Check"))
                } else {
                    format!("{name} ({status})")
                };
                let mut row = div()
                    .id(row_id)
                    .px_2()
                    .py_1()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .rounded_sm()
                    .flex()
                    .items_center()
                    .gap_2()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                            .build(window, cx)
                    })
                    .child(
                        div()
                            .w(px(6.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgb(group_color))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(TEXT))
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(group_color))
                            .child(status),
                    );
                if let Some(url) = check_url {
                    row = row.cursor_pointer().on_click(cx.listener(move |_, _, _, cx| {
                        cx.open_url(&url);
                    }));
                }
                container = container.child(row);
            }
        }
        container.into_any_element()
    }
}
