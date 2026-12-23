//! Read-only GitHub Pull Request comments section and workspace file-location navigation.
use super::*;
use alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file;
use alera_gpui_desktop::pull_request_monitor::{
    self as monitor, format_comment_timestamp, PullRequestComment,
};

fn comment_review_state_color(label: &str) -> u32 {
    match label {
        "Approved" => AGENT_DONE,
        "Changes requested" => 0xe66b6b,
        _ => MUTED,
    }
}

impl Workbench {
    pub(super) fn refresh_pull_request_comments(&mut self, number: u64, cx: &mut Context<Self>) {
        self.pull_request_ui.comments_loading = true;
        self.pull_request_ui.comments_error = None;
        self.pull_request_ui.comments_request =
            self.pull_request_ui.comments_request.wrapping_add(1);
        let request = self.pull_request_ui.comments_request;
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { monitor::fetch_pull_request_comments(&root, number) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.pull_request_ui.comments_request != request
                    || view.pull_request_ui.selected_number != Some(number)
                {
                    return;
                }
                view.pull_request_ui.comments_loading = false;
                view.pull_request_ui.comments_loaded = true;
                match result {
                    Ok(items) => {
                        view.pull_request_ui.comments = items;
                        view.pull_request_ui.comments_error = None;
                    }
                    Err(error) => {
                        view.pull_request_ui.comments.clear();
                        view.pull_request_ui.comments_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_pull_request_comment_location(
        &mut self,
        relative_path: String,
        line: Option<u64>,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.model.root();
        let Some(path) = resolve_compared_worktree_file(root, root, Path::new(&relative_path))
        else {
            self.model
                .set_status("Comment file is not available in the current workspace");
            cx.notify();
            return;
        };
        let target_line = line.and_then(|value| usize::try_from(value).ok()).filter(|n| *n > 0);
        if let Some(opened) =
            self.focus_detached_editor_path(&path, target_line.map(|row| (row, 1)), cx)
        {
            if opened {
                return;
            }
        }
        if beside {
            if !self.open_file_beside(&path, window, cx) {
                return;
            }
        } else if let Some((pane, instance)) = self.editor_instance_for_path(&path, cx) {
            if !self.focus_editor_instance(pane, instance, cx) {
                return;
            }
            self.release_primary_center_overlays(pane);
            self.explorer_preview_active = false;
        } else {
            if !self.model.open_path(&path) {
                self.model
                    .set_status("Comment file could not be opened in the editor");
                cx.notify();
                return;
            }
            self.open_editor(cx);
        }
        if let Some(row) = target_line {
            if let Some(editor) = self.focused_editor().filter(|owner| {
                let editor = owner.read(cx);
                !editor.tabs_empty() && editor.document().path() == Some(path.as_path())
            }) {
                if editor
                    .update(cx, |editor, cx| {
                        editor.navigate_to_content_hit_in_window(&path, row, 1, window, cx)
                    })
                    .is_ok()
                {
                    window.focus(&editor.read(cx).focus_handle(cx), cx);
                }
            }
        }
    }

    pub(super) fn render_pr_comments_section(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let loading = self.pull_request_ui.comments_loading;
        let loaded = self.pull_request_ui.comments_loaded;
        let error = self.pull_request_ui.comments_error.clone();
        let comments = self.pull_request_ui.comments.clone();
        let heading = if comments.is_empty() {
            tr(locale, "Comments").to_owned()
        } else {
            format!("{} ({})", tr(locale, "Comments"), comments.len())
        };

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(MUTED))
                    .child(heading),
            )
            .when(loading && comments.is_empty(), |col| {
                col.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(locale, "Loading comments...")),
                )
            })
            .when_some(error, |col, message| {
                col.child(div().text_xs().text_color(rgb(MUTED)).child(message))
            })
            .when(
                !loading && loaded && comments.is_empty() && self.pull_request_ui.comments_error.is_none(),
                |col| {
                    col.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(tr(locale, "No comments yet")),
                    )
                },
            )
            .children(
                comments
                    .into_iter()
                    .enumerate()
                    .map(|(index, comment)| self.render_pr_comment_card(index, comment, cx)),
            )
            .into_any_element()
    }

    fn render_pr_comment_card(
        &self,
        index: usize,
        comment: PullRequestComment,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let timestamp = format_comment_timestamp(&comment.created_at);
        let location_label = comment.path.as_ref().map(|path| match comment.line {
            Some(line) => format!("{path}:{line}"),
            None => path.clone(),
        });
        let open_url = comment.url.clone();
        let jump_path = comment.path.clone().filter(|_| comment.local_available);
        let jump_line = comment.line;

        div()
            .id(("pr-comment-card", index))
            .p_2()
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_md()
            .bg(rgb(PANEL))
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
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .child(comment.author),
                    )
                    .when_some(comment.review_state, |row, state| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(rgb(comment_review_state_color(state)))
                                .child(tr(locale, state)),
                        )
                    })
                    .when(!timestamp.is_empty(), |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(timestamp),
                        )
                    })
                    .when_some(open_url, |row, url| {
                        row.child(
                            icon_button(
                                ("pr-comment-open", index),
                                UiIcon::PanelRight,
                                tr(locale, "Open Comment"),
                                false,
                            )
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.open_url(&url);
                            })),
                        )
                    }),
            )
            .when_some(location_label, |col, location| {
                col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(icon(UiIcon::Code, 12., MUTED))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(location),
                        )
                        .when_some(jump_path, |row, relative| {
                            row.child(
                                icon_button(
                                    ("pr-comment-location", index),
                                    UiIcon::File,
                                    tr(locale, "Open Comment Location"),
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        let beside =
                                            Self::is_open_beside_modifier(&event.modifiers());
                                        this.open_pull_request_comment_location(
                                            relative.clone(),
                                            jump_line,
                                            beside,
                                            window,
                                            cx,
                                        );
                                    },
                                )),
                            )
                        })
                        .when(comment.resolved, |row| {
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(rgb(AGENT_DONE))
                                    .child(tr(locale, "Resolved")),
                            )
                        }),
                )
            })
            .child(div().text_xs().text_color(rgb(TEXT)).child(comment.body))
            .into_any_element()
    }
}
