//! In-panel GitHub Pull Request creation composer matching Classic field and safety gates.
use super::*;
use alera_gpui_desktop::pull_request_monitor as monitor;

impl Workbench {
    pub(super) fn open_pull_request_create_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_pull_request_list_for_workspace();
        if self.pull_request_ui.action_busy {
            return;
        }
        let Some(_head) = self.current_git_branch() else {
            self.model.set_info_status(tr(
                self.settings_menu_locale,
                "Switch to a branch before creating a pull request.",
            ));
            cx.notify();
            return;
        };
        let locale = self.settings_menu_locale;
        self.pull_request_ui.selected_number = None;
        self.pull_request_ui.create_open = true;
        self.pull_request_ui.action_error = None;
        let base_input = self.ensure_create_input(true, tr(locale, "Base Branch"), cx);
        if base_input.read(cx).query().trim().is_empty() {
            base_input.update(cx, |input, cx| {
                let _ = input.set_query("main", cx);
            });
        }
        let title_input = self.ensure_create_input(false, tr(locale, "Title"), cx);
        let _ = self.ensure_create_body_input(cx);
        window.focus(&title_input.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn close_pull_request_create_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pull_request_ui.action_busy {
            return;
        }
        for input in [
            self.pull_request_ui.create_base_input.clone(),
            self.pull_request_ui.create_title_input.clone(),
            self.pull_request_ui.create_body_input.clone(),
        ]
        .into_iter()
        .flatten()
        {
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return;
            }
        }
        self.pull_request_ui.create_open = false;
        self.pull_request_ui.action_error = None;
        self.pull_request_ui.create_title_input = None;
        self.pull_request_ui.create_base_input = None;
        self.pull_request_ui.create_body_input = None;
        cx.notify();
    }

    fn ensure_create_input(
        &mut self,
        is_base: bool,
        placeholder: String,
        cx: &mut Context<Self>,
    ) -> Entity<QuickOpenInput> {
        let slot = if is_base {
            &mut self.pull_request_ui.create_base_input
        } else {
            &mut self.pull_request_ui.create_title_input
        };
        if let Some(existing) = slot {
            return existing.clone();
        }
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(placeholder, cx));
        cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify())
            .detach();
        *slot = Some(input.clone());
        input
    }

    fn ensure_create_body_input(&mut self, cx: &mut Context<Self>) -> Entity<QuickOpenInput> {
        if let Some(existing) = &self.pull_request_ui.create_body_input {
            return existing.clone();
        }
        let placeholder = tr(self.settings_menu_locale, "Description");
        let input = cx.new(|cx| QuickOpenInput::pull_request_comment(placeholder, cx));
        cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify())
            .detach();
        self.pull_request_ui.create_body_input = Some(input.clone());
        input
    }

    fn submit_pull_request_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pull_request_ui.action_busy {
            return;
        }
        let Some(head) = self.current_git_branch().map(str::to_owned) else {
            self.pull_request_ui.action_error = Some(
                tr(
                    self.settings_menu_locale,
                    "Switch to a branch before creating a pull request.",
                ),
            );
            cx.notify();
            return;
        };
        let (Some(base_input), Some(title_input), Some(body_input)) = (
            self.pull_request_ui.create_base_input.clone(),
            self.pull_request_ui.create_title_input.clone(),
            self.pull_request_ui.create_body_input.clone(),
        ) else {
            return;
        };
        for input in [&base_input, &title_input, &body_input] {
            if !input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                return;
            }
        }
        let base = base_input.read(cx).query().trim().to_owned();
        let title = title_input.read(cx).query().to_owned();
        let body = body_input.read(cx).query().to_owned();
        let draft = self.pull_request_ui.create_draft;
        if let Err(error) = monitor::build_create_args("owner/repo", &base, &head, &title, draft) {
            self.pull_request_ui.action_error = Some(error.to_owned());
            cx.notify();
            return;
        }
        if let Err(error) = monitor::validate_pr_body_optional(&body) {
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
                    monitor::create_pull_request(&root, &base, &head, &title, &body, draft)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.pull_request_ui.action_request != request
                {
                    return;
                }
                view.pull_request_ui.action_busy = false;
                match result {
                    Ok(created_number) => {
                        view.pull_request_ui.create_open = false;
                        view.pull_request_ui.action_error = None;
                        view.pull_request_ui.create_title_input = None;
                        view.pull_request_ui.create_base_input = None;
                        view.pull_request_ui.create_body_input = None;
                        view.model
                            .set_success_status(tr(view.settings_menu_locale, "Pull request created."));
                        view.refresh_pull_request_list(true, cx);
                        if let Some(number) = created_number {
                            view.open_pull_request_detail(number, cx);
                        }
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

    pub(super) fn render_pull_request_create_panel(
        &mut self,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let head = self
            .current_git_branch()
            .unwrap_or("HEAD")
            .to_owned();
        let base_input = self.ensure_create_input(true, tr(locale, "Base Branch"), cx);
        let title_input = self.ensure_create_input(false, tr(locale, "Title"), cx);
        let body_input = self.ensure_create_body_input(cx);
        let draft = self.pull_request_ui.create_draft;
        let action_busy = self.pull_request_ui.action_busy;
        let action_error = self.pull_request_ui.action_error.clone();

        div()
            .id("right-pr-create-panel")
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
                            "pr-create-back",
                            UiIcon::ChevronLeft,
                            tr(locale, "Back"),
                            false,
                        )
                        .disabled(action_busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_pull_request_create_panel(window, cx);
                        })),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(tr(locale, "Create Pull Request")),
                    ),
            )
            .child(
                div()
                    .id("pr-create-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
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
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "Head Branch")),
                            )
                            .child(div().text_xs().text_color(rgb(TEXT)).child(head)),
                    )
                    .child(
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
                            .child(div().id("pr-create-base").child(base_input)),
                    )
                    .child(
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
                            .child(div().id("pr-create-title").child(title_input)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "Description")),
                            )
                            .child(div().id("pr-create-body").child(body_input)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                native_components::choice_button(
                                    "pr-create-draft-false",
                                    tr(locale, "Ready"),
                                    !draft,
                                    !action_busy,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.pull_request_ui.create_draft = false;
                                    cx.notify();
                                })),
                            )
                            .child(
                                native_components::choice_button(
                                    "pr-create-draft-true",
                                    tr(locale, "Draft"),
                                    draft,
                                    !action_busy,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.pull_request_ui.create_draft = true;
                                    cx.notify();
                                })),
                            ),
                    )
                    .when_some(action_error, |col, message| {
                        col.child(div().text_xs().text_color(rgb(0xe66b6b)).child(tr_message(locale, &message)))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_1()
                            .child(
                                native_components::action_button(
                                    "pr-create-cancel",
                                    tr(locale, "Cancel"),
                                    false,
                                    false,
                                )
                                .disabled(action_busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_pull_request_create_panel(window, cx);
                                })),
                            )
                            .child(
                                native_components::action_button(
                                    "pr-create-submit",
                                    tr(locale, "Create Pull Request"),
                                    true,
                                    false,
                                )
                                .disabled(action_busy)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_pull_request_create(window, cx);
                                })),
                            ),
                    ),
            )
            .into_any_element()
    }
}
