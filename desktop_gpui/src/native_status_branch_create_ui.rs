//! The footer's explicit local branch action. It is not a Graph-row or
//! Source Control picker action.
use super::*;
use gpui_kit::component::checkbox::Checkbox;
use std::cell::Cell;

#[path = "status_branch_creation.rs"]
mod mutation;

impl Workbench {
    fn status_create_branch_snapshot(
        &self,
    ) -> Option<&alera_gpui_desktop::git_inspect::GitSnapshot> {
        if self.scoped_git.active()
            || self.git_action_busy
            || self.git_loading
            || !self.git_metadata_queue.ready()
        {
            return None;
        }
        self.git_snapshot.as_ref().filter(|snapshot| {
            snapshot.has_head_commit && snapshot.repository_root.as_path() == self.model.root()
        })
    }

    pub(super) fn render_status_create_branch_action(
        &self,
        generation: u64,
        ticket: u64,
        viewport: &Rc<BranchPickerViewport>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let viewport = viewport.clone();
        let locale = self.settings_menu_locale;
        let label = alera_gpui_desktop::native_i18n::tr(locale, "Create Local Branch");
        let enabled = self.status_create_branch_snapshot().is_some();
        native_components::graph_review_action(
            "status-create-branch-entry",
            enabled,
            native_components::action_button("status-create-branch", label, false, false).on_click(
                cx.listener(move |view, _, window, cx| {
                    if !enabled
                        || !viewport.is_active()
                        || !view.git_center_branch_picker_current(
                            GitGraphBranchPickerMode::StatusSwitch,
                            generation,
                            ticket,
                        )
                        || view.status_create_branch_snapshot().is_none()
                        || !view
                            .git_branch_picker_input
                            .update(cx, |input, cx| input.form_action_ready(window, cx))
                    {
                        return;
                    }
                    view.dismiss_git_center_branch_picker(ticket, cx);
                    cx.defer_in(window, move |view, window, cx| {
                        if view.workspace_generation == generation
                            && view.git_branch_picker_ticket == ticket
                            && view.git_branch_picker_mode.is_none()
                        {
                            view.open_status_create_branch_dialog(generation, window, cx);
                        }
                    });
                }),
            ),
        )
        .into_any_element()
    }

    fn open_status_create_branch_dialog(
        &mut self,
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) || generation != self.workspace_generation {
            return;
        }
        let Some(snapshot) = self.status_create_branch_snapshot() else {
            return;
        };
        let branch = snapshot.branch.clone();
        let root = snapshot.repository_root.clone();
        let request = self.git_action_request;
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let name_label = alera_gpui_desktop::native_i18n::tr(locale, "New Branch Name");
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(name_label.clone(), cx));
        cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify())
            .detach();
        let switch_after = Rc::new(Cell::new(mutation::DEFAULT_SWITCH_AFTER_CREATE));
        let armed = Rc::new(Cell::new(true));
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let tr = |message| alera_gpui_desktop::native_i18n::tr(locale, message);
            if first_focus.replace(false) {
                window.focus(&input.read(cx).focus_handle(cx), cx);
            }
            let value = input.read(cx).query().to_owned();
            let switch = switch_after.get();
            let (current, exists, dirty) = owner
                .upgrade()
                .map(|entity| {
                    entity.update(cx, |view, cx| {
                        let current =
                            view.status_create_branch_current(generation, request, &root, &branch);
                        let exists = view
                            .git_local_branches
                            .iter()
                            .any(|candidate| candidate == &value);
                        (current, exists, switch && view.editor_dirty(cx))
                    })
                })
                .unwrap_or((false, false, false));
            let current = armed.get() && current;
            let valid = mutation::valid_new_branch(&value);
            let validation = if !current {
                "Branch context changed. Close and reopen branch search."
            } else if exists {
                "Name already exists. Choose a different name."
            } else if dirty {
                "Save unsaved editor buffers before changing Git"
            } else if !valid {
                "Enter a valid local branch name."
            } else {
                "The new branch starts at the current commit."
            };
            let can_submit = current && valid && !exists && !dirty;
            let toggled = switch_after.clone();
            let submit_switch = switch_after.clone();
            let cancel_input = input.clone();
            let footer_input = input.clone();
            let submit_input = input.clone();
            let close_armed = armed.clone();
            let submit_armed = armed.clone();
            let submit_owner = owner.clone();
            let submit_root = root.clone();
            let submit_base = branch.clone();
            let title = tr("Create Local Branch");
            let width = (f32::from(window.viewport_size().width) - 48.).clamp(260., 460.);
            dialog
                .title(title.clone())
                .w(px(width))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    cancel_input.update(cx, |input, cx| input.form_action_ready(window, cx))
                })
                .on_close(move |_, _, _| close_armed.set(false))
                .child(
                    div()
                        .id("status-create-branch-dialog")
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(format!("{}: {branch}", tr("Current branch"))),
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
                                        .child(name_label.clone()),
                                )
                                .child(input.clone()),
                        )
                        .child(
                            Checkbox::new("status-create-branch-switch")
                                .label(tr("Switch after creating"))
                                .checked(switch)
                                .disabled(!current)
                                .on_change({
                                    let owner = owner.clone();
                                    let armed = armed.clone();
                                    move |checked: &bool, _, cx: &mut App| {
                                        if armed.get() {
                                            toggled.set(*checked);
                                            let _ = owner.update(cx, |_, cx| cx.notify());
                                        }
                                    }
                                }),
                        )
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(validation)))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    native_components::action_button(
                                        "status-create-branch-cancel",
                                        tr("Cancel"),
                                        false,
                                        false,
                                    )
                                    .on_click(
                                        move |_, window, cx| {
                                            if footer_input.update(cx, |input, cx| {
                                                input.form_action_ready(window, cx)
                                            }) {
                                                window.close_dialog(cx);
                                            }
                                        },
                                    ),
                                )
                                .child(native_components::graph_review_action(
                                    "status-create-branch-submit-action",
                                    can_submit,
                                    native_components::action_button(
                                        "status-create-branch-submit",
                                        title,
                                        true,
                                        false,
                                    )
                                    .on_click(
                                        move |_, window, cx| {
                                            if !can_submit
                                                || !submit_armed.get()
                                                || !submit_input.update(cx, |input, cx| {
                                                    input.form_action_ready(window, cx)
                                                })
                                                || submit_input.read(cx).query() != value
                                                || submit_switch.get() != switch
                                            {
                                                return;
                                            }
                                            let launched = submit_owner
                                                .update(cx, |view, cx| {
                                                    if !view.status_create_branch_current(
                                                        generation,
                                                        request,
                                                        &submit_root,
                                                        &submit_base,
                                                    ) || (switch && view.editor_dirty(cx))
                                                        || view
                                                            .git_local_branches
                                                            .iter()
                                                            .any(|branch| branch == &value)
                                                        || !submit_armed.replace(false)
                                                    {
                                                        return false;
                                                    }
                                                    view.run_status_create_branch(
                                                        submit_root.clone(),
                                                        submit_base.clone(),
                                                        value.clone(),
                                                        switch,
                                                        cx,
                                                    );
                                                    true
                                                })
                                                .unwrap_or(false);
                                            if launched {
                                                window.close_dialog(cx);
                                            }
                                        },
                                    ),
                                )),
                        ),
                )
        });
        cx.notify();
    }

    fn status_create_branch_current(
        &self,
        generation: u64,
        request: u64,
        root: &Path,
        branch: &str,
    ) -> bool {
        self.workspace_generation == generation
            && self.git_action_request == request
            && self
                .status_create_branch_snapshot()
                .is_some_and(|snapshot| {
                    snapshot.repository_root.as_path() == root && snapshot.branch == branch
                })
    }

    fn run_status_create_branch(
        &mut self,
        root: PathBuf,
        base: String,
        name: String,
        switch_after: bool,
        cx: &mut Context<Self>,
    ) {
        self.git_action_request = self.git_action_request.wrapping_add(1);
        let ticket = self.git_action_request;
        let generation = self.workspace_generation;
        self.git_action_busy = true;
        self.git_sensitive_armed = None;
        self.git_metadata_queue.invalidate();
        self.git_metadata_error = None;
        self.git_action_status = "Creating local branch…".into();
        self.model.set_status(self.git_action_status.clone());
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_spawn(async move {
                    mutation::create_local_branch(&root, &base, &name, switch_after)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_action_request != ticket {
                    return;
                }
                view.git_action_busy = false;
                view.git_action_status = match result {
                    Ok(message) => message,
                    Err(error) => error,
                };
                view.model.set_status(view.git_action_status.clone());
                view.git_snapshot = None;
                view.refresh_git(cx);
                if view.git_history_open {
                    view.git_history_loading = false;
                    view.git_history_request = view.git_history_request.wrapping_add(1);
                    view.refresh_git_history(cx);
                }
                view.refresh_worktrees(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
