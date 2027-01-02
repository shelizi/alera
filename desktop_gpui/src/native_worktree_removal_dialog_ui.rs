//! The questions before a Worktree is removed: what goes, whether its local
//! branch goes too, and once more when that branch is not merged.
use super::*;
use alera_gpui_desktop::editor::UnsavedBelow;
use alera_gpui_desktop::worktree_progress::{BranchRemoval, UnmergedBranch};
use native_delete_question::delete_footer;
use gpui_kit::component::checkbox::Checkbox;
use std::cell::Cell;

/// A Worktree as the Host registered it.
#[derive(Clone)]
pub(super) struct RemovalTarget {
    pub id: String,
    pub root: PathBuf,
    pub path: PathBuf,
}

const SHOWN_UNSAVED: usize = 8;
const UNREADABLE: &str = "Some saved drafts could not be read. There may be unsaved changes in them.";

/// The question is only left out where nothing unsaved goes with the folder.
fn needs_question(confirm: bool, unsaved: &UnsavedBelow) -> bool {
    confirm || !unsaved.is_empty()
}

fn unsaved_lines(unsaved: &[String], locale: UiLocale) -> Vec<String> {
    let mut lines: Vec<String> = unsaved.iter().take(SHOWN_UNSAVED)
        .map(|name| if name == "Untitled" { tr(locale, "Untitled") } else { name.clone() })
        .collect();
    if unsaved.len() > SHOWN_UNSAVED {
        lines.push(tr(locale, "{count} more")
            .replace("{count}", &(unsaved.len() - SHOWN_UNSAVED).to_string()));
    }
    lines
}

/// What exists only in Alera, and whether there may be more.
pub(super) fn unsaved_list(unsaved: &UnsavedBelow, locale: UiLocale) -> Option<gpui::Div> {
    (!unsaved.is_empty()).then(|| {
        div().min_w_0().flex().flex_col().gap_1().text_sm()
            .when(!unsaved.names.is_empty(), |list| list
                .child(div().text_color(rgb(AGENT_WAITING)).child(tr(locale, "Files with unsaved changes:")))
                .children(unsaved_lines(&unsaved.names, locale).into_iter()
                    .map(|line| div().min_w_0().truncate().child(line))))
            .when(unsaved.unreadable, |list| list
                .child(div().text_color(rgb(AGENT_WAITING)).child(tr(locale, UNREADABLE))))
    })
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
        let folder = dunce::canonicalize(&target.path).unwrap_or_else(|_| target.path.clone());
        if self.model.root().starts_with(&folder) {
            if let Some(reason) = self.removal_leave_refusal(cx) {
                self.model.set_info_status(reason);
                cx.notify();
                return;
            }
        }
        let unsaved = self.unsaved_below(&folder, cx);
        if !needs_question(self.native_settings.confirm_workspace_removal, &unsaved) {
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
                    view.confirm_worktree_removal(target, name, branch, offered, unsaved, window, cx);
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
        unsaved: UnsavedBelow,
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
                .description(div().min_w_0().flex().flex_col().gap_2().text_sm()
                    .child(message.clone())
                    .children(unsaved_list(&unsaved, locale))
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
                .footer(delete_footer(
                    locale,
                    tr(locale, if deleting { "Remove with Branch" } else { "Remove Worktree" }),
                    std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                        let branch = chosen.get().then(BranchRemoval::default);
                        let _ = owner.update(cx, |view, cx| {
                            view.begin_registered_worktree_removal(target.clone(), branch, window, cx);
                        });
                    }),
                ))
                .on_ok(|_, _, _| false)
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
                .description(div().min_w_0().flex().flex_col().gap_2().text_sm()
                    .child(div().text_color(rgb(TEXT)).child(message.clone()))
                    .child(tr(locale, "Nothing has been closed or deleted yet. Cancel keeps everything as it is.")))
                .footer(delete_footer(
                    locale,
                    tr(locale, "Remove with Branch"),
                    std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                        let branch = BranchRemoval { confirmed_tip: Some(tip.clone()) };
                        let _ = owner.update(cx, |view, cx| {
                            view.begin_registered_worktree_removal(target.clone(), Some(branch), window, cx);
                        });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_files_are_asked_about_and_named_even_without_the_setting() {
        let unsaved: Vec<String> = (0..10).map(|index| format!("src/{index}.rs")).collect();
        let named = UnsavedBelow { names: unsaved.clone(), unreadable: false };
        let unreadable = UnsavedBelow { names: Vec::new(), unreadable: true };
        assert!(needs_question(false, &named));
        assert!(needs_question(false, &unreadable));
        assert!(needs_question(true, &UnsavedBelow::default()));
        assert!(!needs_question(false, &UnsavedBelow::default()));
        for locale in UiLocale::ALL {
            assert!(unsaved_list(&unreadable, locale).is_some());
            assert!(locale == UiLocale::English || tr(locale, UNREADABLE) != UNREADABLE);
        }
        for locale in UiLocale::ALL {
            let lines = unsaved_lines(&unsaved, locale);
            assert_eq!(lines.len(), SHOWN_UNSAVED + 1);
            assert_eq!(lines[0], "src/0.rs");
            assert!(lines[SHOWN_UNSAVED].contains('2'), "{lines:?}");
            assert_eq!(unsaved_lines(&unsaved[..2], locale).len(), 2);
        }
    }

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
