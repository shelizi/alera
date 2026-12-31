//! Classic's right-click menu for the status bar branch chip and every row of
//! its branch list.

use super::*;
use crate::native_branch_picker_ui::BranchRowContextMenu;
use alera_gpui_desktop::workbench_toast::ToastTone;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use std::cell::Cell;

/// Painted by the workbench rather than the row, because the branch list may
/// scroll, reload or close while its menu is open.
pub(crate) struct BranchRowMenu {
    menu: Entity<PopupMenu>,
    position: gpui::Point<gpui::Pixels>,
    _dismiss: gpui::Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BranchAction {
    Switch,
    OpenWorktree,
    Pull,
    Push,
    Copy,
    Rename,
    Compare,
    Merge,
    Delete,
}

impl BranchAction {
    fn label(self) -> &'static str {
        match self {
            Self::Switch => "Switch to Branch",
            Self::OpenWorktree => "Switch to Worktree",
            Self::Pull => "Pull Branch",
            Self::Push => "Push Branch",
            Self::Copy => "Copy Branch Name",
            Self::Rename => "Rename Branch...",
            Self::Compare => "Compare Files with Current Branch",
            Self::Merge => "Merge into Current Branch",
            Self::Delete => "Delete Branch",
        }
    }
}

/// Classic's order, with a separator between groups.
fn branch_actions(selected: bool, attached: bool, has_worktree: bool, idle: bool) -> Vec<Vec<BranchAction>> {
    let mut groups = Vec::new();
    if !selected && idle {
        groups.push(vec![if has_worktree { BranchAction::OpenWorktree } else { BranchAction::Switch }]);
    }
    groups.push(vec![BranchAction::Pull, BranchAction::Push]);
    let mut manage = vec![BranchAction::Copy];
    if idle {
        manage.push(BranchAction::Rename);
        if !selected && attached {
            manage.extend([BranchAction::Compare, BranchAction::Merge]);
        }
    }
    groups.push(manage);
    groups.push(vec![BranchAction::Delete]);
    groups
}

impl Workbench {
    pub(super) fn status_branch_menu(
        owner: gpui::WeakEntity<Self>, branch: String, generation: u64,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |mut menu, _, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            let Some(entity) = owner.upgrade() else { return menu; };
            let view = entity.read(cx);
            let locale = view.settings_menu_locale;
            let idle = !view.git_action_busy && !view.worktree_busy;
            let current = view.current_status_branch();
            let selected = current.as_deref() == Some(branch.as_str());
            let has_worktree = view.worktrees.iter().any(|entry| entry.branch.as_deref() == Some(branch.as_str()));
            for (index, group) in branch_actions(selected, current.is_some(), has_worktree, idle).into_iter().enumerate() {
                if index > 0 { menu = menu.separator(); }
                for action in group {
                    let owner = owner.clone();
                    let branch = branch.clone();
                    let blocked = match action {
                        BranchAction::Pull | BranchAction::Push => !idle,
                        // Git refuses to delete a branch that a checkout still uses.
                        BranchAction::Delete => !idle || selected || has_worktree,
                        _ => false,
                    };
                    menu = menu.item(
                        PopupMenuItem::new(tr(locale, action.label()))
                            .disabled(blocked)
                            .on_click(move |_, window, cx| {
                                let owner = owner.clone();
                                let branch = branch.clone();
                                // Dialogs open only after the menu has returned focus.
                                window.defer(cx, move |window, cx| {
                                    let _ = owner.update(cx, |view, cx| {
                                        view.run_status_branch_action(action, branch, generation, window, cx);
                                    });
                                });
                            }),
                    );
                }
            }
            menu
        }
    }

    /// The checked-out local branch, or `None` for a detached HEAD.
    fn current_status_branch(&self) -> Option<String> {
        self.git_snapshot.as_ref()
            .filter(|snapshot| snapshot.repository_root.as_path() == self.git_root())
            .map(|snapshot| snapshot.branch.clone())
            .filter(|branch| self.git_local_branches.contains(branch))
    }

    pub(super) fn branch_row_context_menu(
        owner: gpui::WeakEntity<Self>, generation: u64, ticket: u64,
    ) -> BranchRowContextMenu {
        Rc::new(move |row, position, window, cx| {
            let builder = Self::status_branch_menu(owner.clone(), row.name.clone(), generation);
            let menu = PopupMenu::build(window, cx, builder);
            let _ = owner.update(cx, |view, cx| {
                if !view.git_center_branch_picker_current(GitGraphBranchPickerMode::StatusSwitch, generation, ticket) {
                    return;
                }
                window.focus(&menu.focus_handle(cx), cx);
                let dismiss = cx.subscribe(&menu, |view: &mut Workbench, menu, _: &gpui::DismissEvent, cx| {
                    if view.status_branch_row_menu.as_ref().is_some_and(|open| open.menu == menu) {
                        view.status_branch_row_menu = None;
                        cx.notify();
                    }
                });
                view.status_branch_row_menu = Some(BranchRowMenu { menu, position, _dismiss: dismiss });
                cx.notify();
            });
        })
    }

    pub(crate) fn render_status_branch_row_menu(&self) -> Option<gpui::AnyElement> {
        let open = self.status_branch_row_menu.as_ref()?;
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(open.position)
                    .snap_to_window_with_margin(px(8.0))
                    .child(open.menu.clone()),
            )
            // Above the branch list, which Kit paints at 100.
            .with_priority(110)
            .into_any_element(),
        )
    }

    fn run_status_branch_action(
        &mut self, action: BranchAction, branch: String, generation: u64,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        // The menu may outlive a Workspace switch or a refreshed inventory.
        if self.workspace_generation != generation { return; }
        if action == BranchAction::Copy {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(branch.clone()));
            let message = tr(self.settings_menu_locale, "Copied branch name: {branch}").replace("{branch}", &branch);
            self.show_toast(ToastTone::Info, message, cx);
            return;
        }
        if !self.git_local_branches.contains(&branch) {
            self.model.set_status("Branch list changed; refresh before selecting");
            cx.notify();
            return;
        }
        self.dismiss_git_center_branch_picker(self.git_branch_picker_ticket, cx);
        let selected = self.current_status_branch().as_deref() == Some(branch.as_str());
        match action {
            BranchAction::Switch | BranchAction::OpenWorktree => {
                if !self.open_graph_branch_worktree(&branch, cx) {
                    self.run_git_action(GitUiAction::SwitchBranch(branch), cx);
                }
            }
            BranchAction::Pull => self.run_git_action(
                if selected { GitUiAction::Pull } else { GitUiAction::PullSelected(branch) }, cx,
            ),
            BranchAction::Push => self.run_git_action(
                if selected { GitUiAction::PushUpstream } else { GitUiAction::PushSelected(branch) }, cx,
            ),
            BranchAction::Rename => self.open_status_branch_rename_dialog(branch, selected, window, cx),
            BranchAction::Compare => {
                if let Some(current) = self.current_status_branch().filter(|_| !selected) {
                    self.start_branch_range_tab(
                        format!("refs/heads/{current}"), format!("refs/heads/{branch}"), None, None, cx,
                    );
                }
            }
            BranchAction::Merge => {
                if !selected { self.open_branch_merge_review(branch, window, cx); }
            }
            BranchAction::Delete => {
                if selected { return; }
                // Pin the exact commit now, so a branch that moves is not deleted.
                match GitActions::open(self.git_root()).and_then(|git| git.graph_local_branch_source(&branch)) {
                    Ok(source) => {
                        let deletion = crate::native_git_graph_operations_ui::StatusBranchDeletion {
                            guard: source.reference, repository: self.git_scope(), generation,
                        };
                        self.request_status_branch_deletion(deletion, branch, false, window, cx);
                    }
                    Err(error) => {
                        self.git_action_status = format!("Git operation refused: {error}");
                        cx.notify();
                    }
                }
            }
            BranchAction::Copy => {}
        }
    }

    fn open_status_branch_rename_dialog(
        &mut self, branch: String, owned: bool, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) || self.git_action_busy { return; }
        // Pin the exact commit now, so a branch that moves is not renamed.
        let source = match GitActions::open(self.git_root()).and_then(|git| git.graph_local_branch_source(&branch)) {
            Ok(source) => source,
            Err(error) => {
                self.git_action_status = format!("Git operation refused: {error}");
                cx.notify();
                return;
            }
        };
        let locale = self.settings_menu_locale;
        let generation = self.workspace_generation;
        let request = self.git_action_request;
        let operation = GitGraphNamedOperation::Rename { owned };
        let name_label = tr(locale, "Branch Name");
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(name_label.clone(), cx));
        input.update(cx, |input, cx| input.set_initial_selected(&branch, cx));
        cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify()).detach();
        let owner = cx.entity().downgrade();
        let armed = Rc::new(Cell::new(true));
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) { window.focus(&input.read(cx).focus_handle(cx), cx); }
            let value = input.read(cx).query().trim().to_owned();
            let (current, exists) = owner.upgrade().map(|entity| {
                let view = entity.read(cx);
                (
                    view.workspace_generation == generation && view.git_action_request == request && !view.git_action_busy,
                    value != branch && view.git_local_branches.contains(&value),
                )
            }).unwrap_or((false, false));
            let current = current && armed.get();
            let valid = operation.valid_name(&value);
            let hint = if !current { Some("Branch context changed. Close and reopen branch search.") }
                else if exists { Some("Name already exists. Choose a different name.") }
                else if !valid { Some("Enter a valid local branch name.") }
                else { None };
            let ready = hint.is_none() && value != branch;
            let submit_owner = owner.clone();
            let submit_source = source.clone();
            let submit_operation = operation.clone();
            let submit_input = input.clone();
            let submit_armed = armed.clone();
            let close_armed = armed.clone();
            let cancel_input = input.clone();
            let width = (f32::from(window.viewport_size().width) - 48.).clamp(260., 420.);
            dialog
                .title(tr(locale, "Rename Branch"))
                .w(px(width))
                .centered()
                .close_button(true)
                .overlay_closable(true)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| cancel_input.update(cx, |input, cx| input.form_action_ready(window, cx)))
                .on_close(move |_, _, _| close_armed.set(false))
                .child(
                    div().id("status-branch-rename").flex().flex_col().gap_3().p_2()
                        .child(div().flex().flex_col().gap_1()
                            .child(div().text_xs().text_color(rgb(MUTED)).child(name_label.clone()))
                            .child(input.clone()))
                        .children(hint.map(|hint| div().text_xs().text_color(rgb(MUTED)).child(tr(locale, hint))))
                        .child(div().flex().justify_end().gap_2()
                            .child(native_components::action_button("status-branch-rename-cancel", tr(locale, "Cancel"), false, false)
                                .on_click(|_, window, cx| window.close_dialog(cx)))
                            .child(native_components::action_button("status-branch-rename-submit", tr(locale, "Rename"), true, false)
                                .disabled(!ready)
                                .on_click(move |_, window, cx| {
                                    if !ready
                                        || !submit_input.update(cx, |input, cx| input.form_action_ready(window, cx))
                                        || submit_input.read(cx).query().trim() != value
                                        || !submit_armed.replace(false)
                                    { return; }
                                    let _ = submit_owner.update(cx, |view, cx| {
                                        if view.workspace_generation == generation && view.git_action_request == request {
                                            view.run_git_action(GitUiAction::GraphNamed {
                                                repository: view.git_scope(), source: submit_source.clone(),
                                                operation: submit_operation.clone(), name: value.clone(),
                                            }, cx);
                                        }
                                    });
                                    window.close_dialog(cx);
                                }))),
                )
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{branch_actions, BranchAction::*};

    #[test]
    fn menu_follows_classic_groups_and_order() {
        assert_eq!(
            branch_actions(false, true, false, true),
            [vec![Switch], vec![Pull, Push], vec![Copy, Rename, Compare, Merge], vec![Delete]],
        );
        assert_eq!(branch_actions(false, true, true, true)[0], [OpenWorktree]);
        assert_eq!(branch_actions(true, true, true, true), [vec![Pull, Push], vec![Copy, Rename], vec![Delete]]);
    }

    #[test]
    fn busy_or_detached_menus_drop_what_cannot_run() {
        assert_eq!(branch_actions(false, true, false, false), [vec![Pull, Push], vec![Copy], vec![Delete]]);
        assert_eq!(branch_actions(false, false, false, true)[2], [Copy, Rename]);
    }
}
