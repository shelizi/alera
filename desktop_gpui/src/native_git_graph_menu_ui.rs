//! Context menus of commits, refs and tracking boundaries in Classic's order.
use super::*;
use crate::native_git_graph_operations_ui::WorkspaceBranch;
use alera_gpui_desktop::git_actions::{GraphOperation, GraphResetMode};
use alera_gpui_desktop::native_i18n::UiLocale;
use crate::native_ui_icons::menu_icon;
use gpui_kit::component::menu::PopupMenu;

type Owner = gpui::WeakEntity<Workbench>;

/// Whether the graph belongs to a worktree that is only looked at.
fn shows_only(owner: &Owner, cx: &App) -> bool {
    owner.upgrade().is_some_and(|view| view.read(cx).read_only_view)
}

/// Dialogs open after the menu has closed, so the focus returns correctly.
fn command(
    owner: &Owner, locale: UiLocale, label: &str, kind: UiIcon,
    run: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + Clone + 'static,
) -> PopupMenuItem {
    let owner = owner.clone();
    PopupMenuItem::new(tr(locale, label)).icon(menu_icon(kind)).on_click(move |_, window, cx| {
        let (owner, run) = (owner.clone(), run.clone());
        window.defer(cx, move |window, cx| {
            let _ = owner.update(cx, |view, cx| run(view, window, cx));
        });
    })
}

fn operation(owner: &Owner, locale: UiLocale, label: &str, kind: UiIcon, target: &GraphCommitTarget, operation: GraphOperation) -> PopupMenuItem {
    let target = target.clone();
    command(owner, locale, label, kind, move |view, window, cx| view.request_graph_operation(target.clone(), operation.clone(), window, cx))
}

fn fitted(menu: PopupMenu, window: &Window) -> PopupMenu {
    menu.scrollable(true).max_h(px((f32::from(window.viewport_size().height) - 60.).max(160.)))
}

impl Workbench {
    pub(super) fn kit_git_graph_commit_menu(
        owner: Owner, target: GraphCommitTarget, parents: usize, locale: UiLocale,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |mut menu, window, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            let oid = target.source.commit_oid.clone();
            let short = oid.get(..7).unwrap_or(&oid).to_owned();
            let (hash, subject) = (oid.clone(), target.subject.clone());
            menu = menu
                .item(command(&owner, locale, "Copy Commit Hash", UiIcon::Copy, move |view, _, cx| view.copy_graph_text("Commit Hash", hash.clone(), cx)))
                .item(command(&owner, locale, "Copy Commit Subject", UiIcon::Copy, move |view, _, cx| view.copy_graph_text("Commit Subject", subject.clone(), cx)))
                .separator();
            if shows_only(&owner, cx) { return fitted(menu, window); }
            // Outside a verified repository only copying is safe.
            let blocked = target.reviewed_repository().is_none();
            let nested = target.reviewed_repository().flatten().is_some();
            let (tag, branch, worktree) = (target.clone(), target.clone(), oid.clone());
            let act = |label: &str, kind, op| operation(&owner, locale, label, kind, &target, op).disabled(blocked);
            menu = menu
                .item(command(&owner, locale, "Add Tag…", UiIcon::Tag, move |view, window, cx| view.prompt_graph_tag(tag.clone(), window, cx)).disabled(blocked))
                .item(command(&owner, locale, "Create Branch Here…", UiIcon::Branch, move |view, window, cx| view.prompt_graph_branch(branch.clone(), window, cx)).disabled(blocked))
                .item(command(&owner, locale, "Create Worktree Here…", UiIcon::Worktree, move |view, window, cx| {
                    view.prompt_graph_worktree(WorkspaceBranch::AtCommit(worktree.clone()), String::new(), window, cx);
                }).disabled(blocked || nested))
                .item(act("Checkout Commit", UiIcon::External, GraphOperation::Checkout { commit: oid.clone() }))
                .item(act("Cherry Pick", UiIcon::GitCommit, GraphOperation::CherryPick { commit: oid.clone() }))
                .item(act("Revert Commit", UiIcon::Reset, GraphOperation::Revert { commit: oid.clone() }))
                .item(act("Drop Commit", UiIcon::Delete, GraphOperation::Drop { commit: oid.clone() }).disabled(blocked || parents == 0))
                .item(act("Merge Into Current Branch", UiIcon::GitMerge, GraphOperation::Merge { reference: oid.clone(), label: short.clone() }))
                .item(act("Rebase Current Branch Onto This Commit", UiIcon::Branch, GraphOperation::Rebase { onto: oid.clone(), label: short }))
                .separator();
            if !blocked {
                let (owner, target, commit) = (owner.clone(), target.clone(), oid);
                menu = menu.submenu_with_icon(Some(menu_icon(UiIcon::Reset)), tr(locale, "Reset Current Branch Here"), window, cx, move |menu, _, _| {
                    [("Soft", GraphResetMode::Soft), ("Mixed", GraphResetMode::Mixed), ("Hard", GraphResetMode::Hard)].into_iter().fold(menu, |menu, (label, mode)| {
                        let (target, commit) = (target.clone(), commit.clone());
                        let owner = owner.clone();
                        menu.item(PopupMenuItem::new(tr(locale, label)).checked(mode == GraphResetMode::Mixed).on_click(move |_, window, cx| {
                            let (owner, target, commit) = (owner.clone(), target.clone(), commit.clone());
                            window.defer(cx, move |window, cx| {
                                let _ = owner.update(cx, |view, cx| view.request_graph_operation(target, GraphOperation::Reset { commit, mode }, window, cx));
                            });
                        }))
                    })
                });
            }
            let archive = target.clone();
            menu = menu.item(command(&owner, locale, "Create Archive…", UiIcon::Archive, move |view, _, cx| view.begin_graph_archive(archive.clone(), cx)));
            fitted(menu, window)
        }
    }

    pub(super) fn kit_git_graph_ref_menu(
        owner: Owner, target: GraphRefTarget, locale: UiLocale,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |mut menu, window, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            let name = target.name().to_owned();
            let commit = target.commit_target();
            let blocked = commit.reviewed_repository().is_none();
            let nested = commit.reviewed_repository().flatten().is_some();
            let act = |label: &str, kind, op| operation(&owner, locale, label, kind, &commit, op).disabled(blocked);
            let label = if target.is_tag() { "Tag" } else { "Branch" };
            menu = menu.label(format!("{} · {name}", tr(locale, label))).separator();
            let read_only = shows_only(&owner, cx);
            let archive = commit.clone();
            let archive = command(&owner, locale, "Create Archive...", UiIcon::Archive, move |view, _, cx| view.begin_graph_archive(archive.clone(), cx));
            let worktree = |label: &str, source: WorkspaceBranch, prompt: Option<String>, disabled: bool| {
                let name = name.clone();
                command(&owner, locale, label, UiIcon::Worktree, move |view, window, cx| match &prompt {
                    Some(initial) => view.prompt_graph_worktree(source.clone(), initial.clone(), window, cx),
                    None => view.open_branch_in_new_workspace(name.clone(), source.clone(), cx),
                }).disabled(blocked || nested || disabled)
            };
            if read_only {
                // Looking at another worktree changes nothing there.
            } else if target.is_tag() {
                menu = menu
                    .item(act("Push Tag", UiIcon::GitPush, GraphOperation::PushTag { name: name.clone() }))
                    .item(act("Delete Tag", UiIcon::Delete, GraphOperation::DeleteTag { name: name.clone() }))
                    .item(archive)
                    .item(worktree("Open in New Worktree...", WorkspaceBranch::AtCommit(commit.source.commit_oid.clone()), Some(String::new()), false));
            } else if target.is_remote() {
                let pull = target.current_head_name().filter(|_| target.is_upstream());
                let local = name.split_once('/').map_or(name.as_str(), |(_, branch)| branch).to_owned();
                menu = menu
                    .item(act("Checkout Remote Branch", UiIcon::Branch, GraphOperation::CheckoutRemote { name: name.clone() }))
                    .item(act("Delete Remote Branch", UiIcon::Delete, GraphOperation::DeleteRemote { name: name.clone() }))
                    .item(act("Pull into Current Branch", UiIcon::GitPull, GraphOperation::PullBranch {
                        name: pull.clone().unwrap_or_default(), current: true,
                    }).disabled(blocked || pull.is_none()))
                    .item(worktree("Open in New Worktree...", WorkspaceBranch::Tracking(name.clone()), Some(local), false));
            } else {
                let current = target.is_current_branch();
                let owned = target.has_worktree();
                let switch = name.clone();
                let switch_target = commit.clone();
                let (label, kind) = if current { ("Current Branch", UiIcon::Branch) }
                    else if owned && !nested { ("Switch to Worktree", UiIcon::Worktree) }
                    else { ("Switch to Branch", UiIcon::Branch) };
                let rename = (commit.clone(), name.clone());
                menu = menu
                    .item(command(&owner, locale, label, kind, move |view, window, cx| {
                        if nested {
                            view.request_graph_operation(switch_target.clone(), GraphOperation::Switch { name: switch.clone() }, window, cx);
                        } else if !view.open_graph_branch_worktree(&switch, cx) {
                            view.run_git_action(GitUiAction::SwitchBranch(switch.clone()), cx);
                        }
                    }).checked(current).disabled(blocked || current))
                    .item(command(&owner, locale, "Rename Branch...", UiIcon::Edit, move |view, window, cx| {
                        view.prompt_graph_rename(rename.0.clone(), rename.1.clone(), window, cx);
                    }).disabled(blocked))
                    .item(act("Delete Branch", UiIcon::Delete, GraphOperation::DeleteBranch { name: name.clone(), force: false }).disabled(blocked || current))
                    .separator()
                    .item(act("Pull Branch", UiIcon::GitPull, GraphOperation::PullBranch { name: name.clone(), current }))
                    .item(act("Push Branch", UiIcon::GitPush, GraphOperation::PushBranch { name: name.clone() }))
                    .separator()
                    .item(act("Merge into Current Branch", UiIcon::GitMerge, GraphOperation::Merge { reference: name.clone(), label: name.clone() }).disabled(blocked || current));
                let rebase = commit.clone();
                let onto = name.clone();
                let title = tr(locale, "Rebase Current Branch onto {branch}").replace("{branch}", &name);
                menu = menu
                    .item(command(&owner, locale, &title, UiIcon::Branch, move |view, window, cx| {
                        view.request_graph_operation(rebase.clone(), GraphOperation::Rebase { onto: onto.clone(), label: onto.clone() }, window, cx);
                    }).disabled(blocked || current))
                    .item(archive)
                    .item(worktree("Open in New Worktree", WorkspaceBranch::Existing, None, current || owned));
            }
            if !read_only { menu = menu.separator(); }
            if !target.is_tag() {
                let compare = target.clone();
                menu = menu.item(command(&owner, locale, "Compare with Branch...", UiIcon::GitCompare, move |view, window, cx| {
                    if compare.current_in(view) { view.open_branch_range_dialog(compare.request(), Some(compare.reference().to_owned()), window, cx); }
                }));
                if !target.is_remote() && !target.is_current_branch() && target.current_head_name().is_some() {
                    let compare = target.clone();
                    menu = menu.item(command(&owner, locale, "Compare Files with Current Branch", UiIcon::File, move |view, _, cx| view.compare_graph_ref_with_current(&compare, cx)));
                }
            }
            if !target.is_tag() && !read_only {
                let favorite = target.clone();
                let enabled = owner.upgrade().is_some_and(|view| {
                    let view = view.read(cx);
                    target.current_in(view) && view.can_edit_graph_favorites_for(target.request())
                });
                menu = menu.item(command(&owner, locale, if target.is_favorite() { "Remove From Favorites" } else { "Add To Favorites" }, UiIcon::Star, move |view, _, cx| {
                    let key = favorite.favorite_key();
                    if favorite.current_in(view) && view.is_graph_favorite(favorite.request(), &key) == favorite.is_favorite() {
                        view.persist_graph_favorite_for(favorite.request(), key, cx);
                    }
                }).disabled(!enabled));
            }
            let (label, noun) = if target.is_tag() { ("Copy Tag Name", "Tag Name") } else { ("Copy Branch Name", "Branch Name") };
            menu = menu.item(command(&owner, locale, label, UiIcon::Copy, move |view, _, cx| view.copy_graph_text(noun, name.clone(), cx)));
            fitted(menu, window)
        }
    }

    /// `changes` and `tracked` say whether Discard and Stash have work to do.
    pub(super) fn kit_git_graph_boundary_menu(
        owner: Owner, target: GraphCommitTarget, changes: bool, tracked: bool, locale: UiLocale,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static {
        move |menu, _, cx| {
            Self::mark_native_context_menu_open(&owner, cx);
            menu.item(command(&owner, locale, "Stash Changes", UiIcon::Stash, |view, _, cx| view.run_git_action(GitUiAction::StashSave, cx)).disabled(!tracked))
                .item(operation(&owner, locale, "Discard All Changes", UiIcon::GitDiscard, &target, GraphOperation::DiscardAll).disabled(!changes))
                .separator()
                .item(command(&owner, locale, "Commit Changes...", UiIcon::GitCommit, |view, window, cx| view.show_source_control_panel(window, cx)))
        }
    }

    pub(super) fn show_source_control_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.right_sidebar_view = RightSidebarView::Git;
        self.right_sidebar_visible = true;
        self.save_sidebar_layout(cx);
        window.focus(&self.git_commit_input.read(cx).focus_handle(cx), cx);
        cx.notify();
    }
}
