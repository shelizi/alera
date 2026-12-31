//! The questions before a Worktree is removed: what goes, whether its local
//! branch goes too, and once more when that branch is not merged.
use super::*;
use alera_gpui_desktop::worktree_progress::{BranchRemoval, UnmergedBranch};
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::checkbox::Checkbox;
use std::cell::Cell;

/// A Worktree as the Host registered it.
#[derive(Clone)]
pub(super) struct RemovalTarget {
    pub id: String,
    pub root: PathBuf,
    pub path: PathBuf,
}

fn unmerged_message(unmerged: &UnmergedBranch, locale: UiLocale) -> String {
    match unmerged.commits {
        Some(count) => tr(locale, "Commits of branch \"{branch}\" that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.")
            .replace("{count}", &count.to_string()),
        None => tr(locale, "Alera cannot tell whether branch \"{branch}\" is merged. Commits that exist only there are lost when it is deleted."),
    }.replace("{branch}", &unmerged.branch)
}

impl Workbench {
    pub(super) fn ask_worktree_removal(
        &mut self,
        target: RemovalTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.worktree_busy || self.mcp_workspace_create_busy || self.worktree_operation_running(&target.path) {
            self.model.set_status("Finish other worktree operations first");
            cx.notify();
            return;
        }
        // Without the question there is no choice either, so the branch stays.
        if !self.native_settings.confirm_workspace_removal {
            self.begin_registered_worktree_removal(target, None, window, cx);
            return;
        }
        let known = self.runtime_catalog.iter().flat_map(|catalog| &catalog.workspaces)
            .find(|workspace| workspace.id == target.id);
        let name = known.map(|workspace| workspace.name.clone()).unwrap_or_default();
        let branch = known.and_then(|workspace| workspace.branch.clone()).filter(|branch| !branch.is_empty());
        let bridge = self.runtime_bridge.clone();
        cx.spawn_in(window, async move |view, cx| {
            let offered = cx.background_spawn(async move {
                bridge.is_some_and(|bridge| bridge.host_can_delete_branches())
            }).await;
            let _ = view.update_in(cx, |view, window, cx| {
                // A second click while the first one was still reading.
                if !window.has_active_dialog(cx) {
                    view.confirm_worktree_removal(target, name, branch, offered, window, cx);
                }
            });
        }).detach();
    }

    fn confirm_worktree_removal(
        &mut self,
        target: RemovalTarget,
        name: String,
        branch: Option<String>,
        offered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let delete_branch = std::rc::Rc::new(Cell::new(false));
        let message = tr(locale, "This closes the terminals and Agents of \"{name}\" and permanently deletes its folder, including files ignored by Git. A folder with uncommitted or untracked files is not deleted. Unsaved editor changes may be lost.")
            .replace("{name}", &name);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let deleting = delete_branch.get();
            let (owner, target, chosen) = (owner.clone(), target.clone(), delete_branch.clone());
            let note = branch.as_ref().map(|branch| tr(locale, if deleting {
                "The local branch \"{branch}\" is deleted too. Branches on a remote stay."
            } else {
                "The branch \"{branch}\" and its commits are kept."
            }).replace("{branch}", branch));
            let choice = note.is_some() && offered;
            let toggle = delete_branch.clone();
            dialog
                .title(tr(locale, "Remove Worktree?"))
                .width(px(460.0))
                .confirm()
                .ok_text(tr(locale, if deleting { "Remove with Branch" } else { "Remove Worktree" }))
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(tr(locale, "Cancel"))
                .description(div().min_w_0().flex().flex_col().gap_2().text_sm()
                    .child(message.clone())
                    .when(choice, |body| body.child(
                        div().pt_1().text_color(rgb(TEXT)).child(
                            Checkbox::new("worktree-removal-delete-branch")
                                .label(tr(locale, "Also Delete Local Branch"))
                                .checked(deleting)
                                .on_change(move |checked: &bool, window, _| {
                                    toggle.set(*checked);
                                    window.refresh();
                                }),
                        ),
                    ))
                    .children(note))
                .on_ok(move |_, window, cx| {
                    let branch = chosen.get().then(BranchRemoval::default);
                    let _ = owner.update(cx, |view, cx| {
                        view.begin_registered_worktree_removal(target.clone(), branch, window, cx);
                    });
                    true
                })
        });
    }

    pub(super) fn confirm_unmerged_branch_removal(
        &mut self,
        target: RemovalTarget,
        unmerged: UnmergedBranch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity().downgrade();
        let locale = self.settings_menu_locale;
        let message = unmerged_message(&unmerged, locale);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, target, tip) = (owner.clone(), target.clone(), unmerged.tip.clone());
            dialog
                .title(tr(locale, "Delete Unmerged Branch?"))
                .width(px(460.0))
                .confirm()
                .ok_text(tr(locale, "Remove with Branch"))
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(tr(locale, "Cancel"))
                .description(div().min_w_0().flex().flex_col().gap_2().text_sm()
                    .child(div().text_color(rgb(TEXT)).child(message.clone()))
                    .child(tr(locale, "Nothing has been closed or deleted yet. Cancel keeps everything as it is.")))
                .on_ok(move |_, window, cx| {
                    let branch = BranchRemoval { confirmed_tip: Some(tip.clone()) };
                    let _ = owner.update(cx, |view, cx| {
                        view.begin_registered_worktree_removal(target.clone(), Some(branch), window, cx);
                    });
                    true
                })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_question_names_the_branch_and_its_commits() {
        let mut unmerged = UnmergedBranch { branch: "feature/x".into(), tip: "a".into(), commits: Some(3) };
        for locale in UiLocale::ALL {
            let shown = unmerged_message(&unmerged, locale);
            assert!(shown.contains("feature/x") && shown.contains('3'), "{shown}");
        }
        unmerged.commits = None;
        assert!(unmerged_message(&unmerged, UiLocale::TraditionalChinese).contains("無法判斷分支「feature/x」"));
    }
}
