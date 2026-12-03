//! Git Graph ref menus shared by commit badges and sidebar refs.
//! Every mutation requires an exact live snapshot and explicit Modal click.
use super::*;
use alera_gpui_desktop::git_actions::{GitGraphRefMutation, valid_graph_remote_name};

#[derive(Clone, Debug)]
pub(super) struct GraphRefTarget {
    reference: String,
    object_oid: String,
    commit_oid: String,
    generation: u64,
    history_request: u64,
    scope: Option<String>,
    current: bool,
    has_worktree: bool,
    favorite: bool,
    remotes: Arc<Vec<String>>,
    current_head: Option<(String, String)>,
}

impl GraphRefTarget {
    fn new(view: &Workbench, reference: String, object_oid: String, commit_oid: String) -> Self {
        Self {
            reference, object_oid, commit_oid,
            generation: view.workspace_generation, history_request: view.installed_graph_request(),
            scope: view.git_history_options.git_diff_root.clone(),
            current: false, has_worktree: false, favorite: false,
            remotes: Arc::new(view.git_history.as_ref().map(|history| history.remotes.clone()).unwrap_or_default()),
            current_head: view.git_history.as_ref().and_then(|history| history.branches.iter().find(|row| row.current && !row.remote)).map(|row| (row.name.clone(), row.oid.clone())),
        }
    }

    pub(super) fn branch(view: &Workbench, row: &GitBranchRow) -> Self {
        let mut target = Self::new(view,
            format!("refs/{}/{}", if row.remote { "remotes" } else { "heads" }, row.name),
            row.oid.clone(), row.oid.clone());
        target.current = row.current;
        target.has_worktree = !row.remote && view.worktrees.iter().any(|entry| entry.branch.as_deref() == Some(row.name.as_str()));
        target.favorite = view.git_history_options.graph_favorites().contains(&target.favorite_key());
        target
    }

    pub(super) fn tag(view: &Workbench, row: &GitTagRow) -> Self {
        Self::new(view, format!("refs/tags/{}", row.name), row.object_oid.clone(), row.oid.clone())
    }

    pub(super) fn from_label(view: &Workbench, label: &str, commit_oid: &str) -> Option<Self> {
        let history = view.git_history.as_ref()?;
        if let Some(name) = label.strip_prefix("refs/tags/") {
            let row = history.tags.iter().find(|tag| tag.name == name && tag.oid == commit_oid)?;
            return Some(Self::tag(view, row));
        }
        let (name, remote) = if let Some(name) = label.strip_prefix("refs/remotes/") { (name, true) }
            else { (label.strip_prefix("refs/heads/").unwrap_or(label), false) };
        let row = history.branches.iter().find(|row| row.name == name && row.remote == remote && row.oid == commit_oid)?;
        Some(Self::branch(view, row))
    }

    fn name(&self) -> &str {
        self.reference.strip_prefix("refs/heads/")
            .or_else(|| self.reference.strip_prefix("refs/remotes/"))
            .or_else(|| self.reference.strip_prefix("refs/tags/"))
            .unwrap_or(&self.reference)
    }
    fn is_tag(&self) -> bool { self.reference.starts_with("refs/tags/") }
    fn is_remote(&self) -> bool { self.reference.starts_with("refs/remotes/") }
    fn favorite_key(&self) -> String {
        if self.is_remote() { self.reference.clone() } else { self.name().to_owned() }
    }
    pub(super) fn current_in(&self, view: &Workbench) -> bool {
        if view.workspace_generation != self.generation || view.git_history_request != self.history_request
            || view.git_history_options.git_diff_root != self.scope || view.git_history_loading || !view.git_history_open {
            return false;
        }
        let Some(history) = view.git_history.as_ref() else { return false; };
        if self.is_tag() {
            history.tags.iter().any(|tag| tag.name == self.name() && tag.oid == self.commit_oid && tag.object_oid == self.object_oid)
        } else {
            history.branches.iter().any(|row| row.name == self.name() && row.remote == self.is_remote()
                && row.oid == self.object_oid && row.current == self.current)
        }
    }
}

impl Workbench {
    /// Explicit comparison of a live Ref. Root local sidebar keeps its
    /// existing merge-base workflow; remote and scoped refs use the central
    /// immutable branch-tip navigator, which resolves the repository scope.
    pub(super) fn compare_graph_ref_with_current(&mut self, target: &GraphRefTarget, cx: &mut Context<Self>) {
        if target.current || target.is_tag() || !target.current_in(self) {
            return;
        }
        if target.scope.is_none() && !target.is_remote() && !self.git_history_tab_open {
            self.compare_git_branch_files(target.name().to_owned(), CompareDirection::CurrentToSelected, cx);
            return;
        }
        if !self.git_history_tab_open || !self.git_graph_center_open {
            self.open_center_git_graph(cx);
        }
        self.compare_git_graph_center_branch(target.favorite_key(), CompareDirection::CurrentToSelected, target.generation, cx);
    }

    pub(super) fn open_graph_ref_mutation_modal(&mut self, target: GraphRefTarget, mutation: GitGraphRefMutation, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) || self.git_action_busy || !target.current_in(self) { return; }
        if matches!(mutation, GitGraphRefMutation::PullCurrentBranch)
            && (!target.current || target.is_remote() || target.is_tag() || target.scope.is_some()) {
            return;
        }
        let (title, detail, destructive) = match &mutation {
            GitGraphRefMutation::DeleteTag => ("Delete Local Tag", "Only the reviewed local tag is deleted. Remote tags and working files are unchanged.".to_owned(), true),
            GitGraphRefMutation::PushTag { remote } => ("Push Tag", format!("Push only this reviewed tag object to remote {remote}. No force or other tags will be pushed."), false),
            GitGraphRefMutation::DeleteMergedBranch => ("Delete Merged Branch", "Only a merged, inactive, non-protected branch with no worktree owner may be deleted.".to_owned(), true),
            GitGraphRefMutation::PullBranch => ("Pull Branch", "Fetch its configured upstream and fast-forward the inactive branch only; no checkout or merge.".to_owned(), false),
            GitGraphRefMutation::PullCurrentBranch => ("Pull Current Branch", "Fetch the current branch's configured upstream and fast-forward the reviewed HEAD and working tree only. Save, commit, or stash changes first. Divergent history is refused; no merge commit or rebase.".to_owned(), false),
            GitGraphRefMutation::PushBranch => ("Push Branch", "Push the selected branch to its configured upstream only. No checkout or force push.".to_owned(), false),
            GitGraphRefMutation::CheckoutRemoteBranch { current_branch, .. } => ("Checkout Remote Branch", format!("Switch from {current_branch} to a new local branch at this exact reviewed commit and configure its upstream. Existing local branches are never overwritten. Save, commit, or stash any changes first."), false),
            GitGraphRefMutation::PullRemoteBranch { current_branch, .. } => ("Pull into Current Branch", format!("Fetch this exact branch and fast-forward {current_branch} only if both reviewed tips are unchanged. No merge commit or rebase. A clean worktree is required."), false),
            GitGraphRefMutation::DeleteRemoteBranch { current_branch, .. } => ("Delete Remote Branch", format!("Delete this branch on the configured remote only if its reviewed tip is still present and merged into {current_branch}. Protected/default branches and live worktree upstreams cannot be deleted. Local branches and files are unchanged."), true),
        };
        let owner = cx.entity().downgrade();
        let action_request = self.git_action_request;
        let armed = std::rc::Rc::new(std::cell::Cell::new(true));
        window.open_dialog(cx, move |dialog, window, cx| {
            let current=armed.get() && owner.upgrade().is_some_and(|entity|{
                let view=entity.read(cx);
                !view.git_action_busy && view.git_action_request==action_request && target.current_in(view)
            });
            let submit_owner = owner.clone();
            let submit_target = target.clone();
            let submit_mutation = mutation.clone();
            let submit_armed = armed.clone();
            let cancel_armed = armed.clone();
            let close_armed = armed.clone();
            let footer_cancel = armed.clone();
            let width = (f32::from(window.viewport_size().width) - 48.).clamp(280., 500.);
            dialog.title(title).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, _| { cancel_armed.set(false); true })
                .on_close(move |_, _, _| { close_armed.set(false); })
                .child(div().flex().flex_col().gap_3().p_2()
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(target.reference.clone()))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!("Object: {}", target.object_oid)))
                    .child(div().text_sm().child(detail.clone()))
                    .when(!current,|body|body.child(div().text_xs().text_color(rgb(MUTED)).child("Reference or workspace changed. Close and reopen this review.")))
                    .child(div().flex().justify_end().gap_2()
                         .child(native_components::graph_review_action("ref-cancel",true,native_components::action_button("graph-ref-cancel", "Cancel", false, false)
                            .on_click(move |_, window, cx| { footer_cancel.set(false); window.close_dialog(cx); })))
                        .child(native_components::graph_review_action(if matches!(mutation,GitGraphRefMutation::PullCurrentBranch) {"ref-current-pull-confirm"} else {"ref-confirm"},current,native_components::action_button("graph-ref-confirm", title, !destructive, destructive)
                            .on_click(move |_, window, cx| {
                                if !current || !submit_armed.replace(false) { return; }
                                let _ = submit_owner.update(cx, |view, cx| {
                                    if view.git_action_request != action_request || view.git_action_busy || !submit_target.current_in(view) {
                                        view.git_action_status = "Git reference or workspace changed; refresh and review again".into();
                                        cx.notify(); return;
                                    }
                                    view.run_git_action(GitUiAction::GraphRefMutation {
                                        scope: submit_target.scope.clone(), reference: submit_target.reference.clone(),
                                        expected: submit_target.object_oid.clone(), mutation: submit_mutation.clone(),
                                    }, cx);
                                });
                                window.close_dialog(cx);
                            })))))
        });
        cx.notify();
    }

    pub(super) fn kit_git_graph_ref_menu(
        owner: gpui::WeakEntity<Self>, target: GraphRefTarget,
    ) -> impl Fn(gpui_kit::component::menu::PopupMenu, &mut Window, &mut Context<gpui_kit::component::menu::PopupMenu>)
        -> gpui_kit::component::menu::PopupMenu + 'static
    {
        move |mut menu, window, cx| {
            let label = if target.is_tag() { "Tag" } else if target.is_remote() { "Remote branch" }
                else if target.current { "Current branch" } else { "Local branch" };
            menu = menu.label(format!("{label}: {}", target.name()));
            let history_target = target.clone();
            let history_owner = owner.clone();
            menu = menu.item(PopupMenuItem::new("Show history").on_click(move |_, _, cx| {
                let _ = history_owner.update(cx, |view, cx| {
                    if history_target.current_in(view) {
                        view.set_git_history_ref(Some(history_target.reference.clone()), cx);
                    }
                });
            }));
            let mutation_item = |title: String, mutation: GitGraphRefMutation| {
                let owner = owner.clone();
                let target = target.clone();
                PopupMenuItem::new(title).on_click(move |_, window, cx| {
                    let owner = owner.clone();
                    let target = target.clone();
                    let mutation = mutation.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |view, cx| view.open_graph_ref_mutation_modal(target, mutation, window, cx));
                    });
                })
            };
            if target.is_tag() {
                let remotes = target.remotes.iter().filter(|name| valid_graph_remote_name(name)).cloned().collect::<Vec<_>>();
                if remotes.is_empty() {
                    menu = menu.item(PopupMenuItem::new("Push Tag (no configured remote)").disabled(true));
                } else {
                    for remote in remotes {
                        menu = menu.item(mutation_item(format!("Push Tag to {remote}…"), GitGraphRefMutation::PushTag { remote }));
                    }
                }
                menu = menu.item(mutation_item("Delete Local Tag…".into(), GitGraphRefMutation::DeleteTag));
            } else {
                let fav_owner = owner.clone();
                let fav_target = target.clone();
                let favorite_enabled=owner.upgrade().is_some_and(|entity|{let view=entity.read(cx);target.current_in(view)&&view.can_edit_graph_git_favorites()});
                menu = menu.item(PopupMenuItem::new(if !favorite_enabled {"Favorites not synchronized"}else if target.favorite { "Remove From Favorites" } else { "Add To Favorites" })
                    .disabled(!favorite_enabled)
                    .on_click(move |_, _, cx| {
                        let _ = fav_owner.update(cx, |view, cx| {
                            let key = fav_target.favorite_key();
                            if fav_target.current_in(view) && view.git_history_options.graph_favorites().contains(&key) == fav_target.favorite {
                                view.persist_shared_git_favorite(key, cx);
                            }
                        });
                    }));
                let range_owner = owner.clone();
                let range_target = target.clone();
                menu = menu.item(PopupMenuItem::new("Compare with Branch…").on_click(move |_, window, cx| {
                    let owner = range_owner.clone();
                    let target = range_target.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            if target.current_in(view) { view.open_branch_range_dialog(Some(target.reference.clone()), window, cx); }
                        });
                    });
                }));
                if !target.current && target.current_head.is_some() {
                    let compare_owner = owner.clone();
                    let compare_target = target.clone();
                    menu = menu.item(PopupMenuItem::new("Compare Files with Current Branch").on_click(move |_, _, cx| {
                        let _ = compare_owner.update(cx, |view, cx| {
                            view.compare_graph_ref_with_current(&compare_target, cx);
                        });
                    }));
                }
                if target.is_remote() {
                    if let Some((current_branch, current_oid)) = &target.current_head {
                        if target.scope.is_none() {
                            menu = menu.item(mutation_item("Checkout Remote Branch…".into(), GitGraphRefMutation::CheckoutRemoteBranch { current_branch: current_branch.clone(), current_oid: current_oid.clone() }));
                            menu = menu.item(mutation_item("Pull into Current Branch…".into(), GitGraphRefMutation::PullRemoteBranch { current_branch: current_branch.clone(), current_oid: current_oid.clone() }));
                        }
                        menu = menu.item(mutation_item("Delete Remote Branch…".into(), GitGraphRefMutation::DeleteRemoteBranch { current_branch: current_branch.clone(), current_oid: current_oid.clone() }));
                    }
                } else {
                    if target.scope.is_none() {
                        let mut actions = Vec::new();
                        if !target.current {
                            actions.push((if target.has_worktree { "Open Existing Worktree" } else { "Switch to Branch" },
                                if target.has_worktree { GitGraphBranchMenuAction::OpenWorktree } else { GitGraphBranchMenuAction::Switch }));
                        }
                        for (label, action) in actions {
                            let owner = owner.clone();
                            let target = target.clone();
                            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |view, cx| {
                                    if target.current_in(view) { view.run_git_graph_branch_menu(target.name().to_owned(), false, action, cx); }
                                });
                            }));
                        }
                    }
                    if target.current && target.scope.is_none() {
                        menu = menu.item(mutation_item("Pull Current Branch…".into(), GitGraphRefMutation::PullCurrentBranch));
                    } else if !target.current && !target.has_worktree {
                        menu = menu.item(mutation_item("Pull Branch…".into(), GitGraphRefMutation::PullBranch));
                        menu = menu.item(mutation_item("Delete Merged Branch…".into(), GitGraphRefMutation::DeleteMergedBranch));
                    }
                    menu = menu.item(mutation_item("Push Branch…".into(), GitGraphRefMutation::PushBranch));
                }
            }
            if target.scope.is_none() {
                let mut named = vec![GitGraphNamedOperation::Worktree];
                if !target.is_tag() && !target.is_remote() && (target.current || !target.has_worktree) {
                    named.push(GitGraphNamedOperation::Rename {owned:target.current});
                }
                for operation in named {
                    let owner = owner.clone();
                    let target = target.clone();
                    menu = menu.item(PopupMenuItem::new(format!("{}…",operation.label())).on_click(move |_,window,cx|{
                        let owner = owner.clone();
                        let target = target.clone();
                        let operation = operation.clone();
                        window.defer(cx,move |window,cx|{
                            let _ = owner.update(cx,|view,cx|{
                                if !target.current_in(view){return;}
                                let mut source = GraphCommitTarget::commit(view,target.commit_oid.clone(),target.reference.clone());
                                source.source.reference = Some((target.reference.clone(),target.object_oid.clone()));
                                view.open_graph_named_dialog(source,operation,window,cx);
                            });
                        });
                    }));
                }
            }
            // Review uses an exact verified repository, unlike unreviewed
            // local-branch switching and worktree/favorites management.
            {
                if !target.current {
                    for operation in [GitGraphCommitOperation::Merge,GitGraphCommitOperation::Rebase] {
                        let owner = owner.clone();
                        let target = target.clone();
                        menu = menu.item(PopupMenuItem::new(format!("{}…",operation.label())).on_click(move |_,window,cx|{
                            let owner = owner.clone();
                            let target = target.clone();
                            window.defer(cx,move |window,cx|{
                                let _ = owner.update(cx,|view,cx|{
                                    if !target.current_in(view){return;}
                                    let mut source = GraphCommitTarget::commit(view,target.commit_oid.clone(),target.reference.clone());
                                    source.source.reference = Some((target.reference.clone(),target.object_oid.clone()));
                                    view.open_graph_commit_review(source,operation,window,cx);
                                });
                            });
                        }));
                    }
                }
            }
            let archive_owner = owner.clone();
            let archive_ref = target.clone();
            menu = menu.item(PopupMenuItem::new("Create Archive (ZIP / TAR)…").on_click(move |_,window,cx|{
                let owner = archive_owner.clone();
                let target = archive_ref.clone();
                window.defer(cx,move |_,cx|{
                    let _ = owner.update(cx,|view,cx|{
                        if !target.current_in(view) { return; }
                        let mut source = GraphCommitTarget::commit(view,target.commit_oid.clone(),target.reference.clone());
                        source.source.reference = Some((target.reference.clone(),target.object_oid.clone()));
                        view.begin_graph_archive(source,cx);
                    });
                });
            }));
            menu = menu.separator();
            for (title, value) in [("Copy Name", target.name().to_owned()), ("Copy Full Ref", target.reference.clone()), ("Copy Commit Hash", target.commit_oid.clone())] {
                menu = menu.item(PopupMenuItem::new(title).on_click(move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()))));
            }
            let height = (f32::from(window.viewport_size().height) - 120.).clamp(160., 480.);
            let _ = cx;
            menu.scrollable(true).max_h(px(height))
        }
    }
}


impl Workbench {
    pub(super) fn render_graph_sidebar_branches(&self, rows: Vec<GitBranchRow>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let count = rows.len();
        let generation = self.workspace_generation;
        let request = self.git_history_request;
        let rows = Arc::new(rows);
        div().flex().flex_col().gap_1()
            .child(div().text_xs().text_color(rgb(TEXT)).child(format!("Branches · {count} · right-click for actions")))
            .child(gpui::uniform_list("git-graph-branches", count, cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                if view.workspace_generation != generation || view.git_history_request != request { return Vec::new(); }
                range.filter_map(|index| rows.get(index).map(|row| (index, row))).map(|(index,row)| {
                    let target = GraphRefTarget::branch(view, row);
                    let click_target = target.clone();
                    let star_target = target.clone();
                    let selected = view.git_history_options.selected_ref.as_deref().is_some_and(|selected| {
                        selected == target.reference || (!row.remote && selected == row.name)
                    });
                    let favorite = target.favorite;
                    let star_enabled = !view.git_history_loading && view.can_edit_graph_git_favorites();
                    let label = format!("{} {}{} · {}", if row.current {"●"} else {"○"}, if row.remote {"☁ "} else {""}, row.name, row.tip);
                    div().id(("git-graph-branch", index)).h(px(26.)).flex().items_center().gap_1()
                        .when(view.git_history_options.supports_shared_favorites(),|line|line.child(native_components::choice_button(("git-graph-favorite",index), if favorite {"★"} else {"☆"}, favorite, true)
                            .disabled(!star_enabled).tooltip(if favorite {"Remove favorite"} else {"Add favorite"})
                            .on_click(cx.listener(move |view, _, _, cx| {
                                cx.stop_propagation();
                                let key = star_target.favorite_key();
                                if star_target.current_in(view) && view.git_history_options.graph_favorites().contains(&key) == favorite {
                                    view.persist_shared_git_favorite(key,cx);
                                }
                            }))))
                        .child(gpui_kit::component::list::ListItem::new(("git-graph-branch-select",index)).flex_1().min_w_0().py_0().h(px(26.)).text_xs()
                            .selected(selected).accessibility_label(label.clone())
                            .child(div().min_w_0().truncate().child(label))
                            .on_click(cx.listener(move |view,_,_,cx| {
                                if !click_target.current_in(view) {return;}
                                view.set_git_history_ref(Some(click_target.reference.clone()), cx);
                                if !click_target.is_remote() && click_target.scope.is_none() {
                                    let name = click_target.name().to_owned();
                                    view.git_branch_input.update(cx, |input,cx| input.set_query(&name,cx));
                                    view.compare_git_branch_files(name, CompareDirection::CurrentToSelected, cx);
                                }
                            }))
                            .context_menu(Self::kit_git_graph_ref_menu(cx.entity().downgrade(),target)))
                        .into_any_element()
                }).collect::<Vec<_>>()
            })).track_scroll(&self.git_sidebar_branch_scroll).h(px(26. * count.min(4) as f32)).w_full())
            .into_any_element()
    }

    pub(super) fn render_graph_sidebar_tags(&self, rows: Vec<GitTagRow>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let count = rows.len();
        let generation = self.workspace_generation;
        let request = self.git_history_request;
        let rows = Arc::new(rows);
        div().flex().flex_col().gap_1()
            .child(div().text_xs().text_color(rgb(TEXT)).child(format!("Tags · {count} · right-click for actions")))
            .child(gpui::uniform_list("git-graph-tags", count, cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                if view.workspace_generation != generation || view.git_history_request != request { return Vec::new(); }
                range.filter_map(|index| rows.get(index).map(|row| (index,row))).map(|(index,row)| {
                    let target = GraphRefTarget::tag(view,row);
                    let click_target = target.clone();
                    let selected = view.git_history_options.selected_ref.as_deref() == Some(target.reference.as_str());
                    gpui_kit::component::list::ListItem::new(("git-graph-tag",index)).w_full().min_w_0().py_0().h(px(26.)).text_xs()
                        .selected(selected).accessibility_label(format!("Tag {} · {}", row.name, row.tip))
                        .child(div().min_w_0().truncate().child(format!("◇ {} · {}",row.name,row.tip)))
                        .on_click(cx.listener(move |view,_,_,cx| {
                            if click_target.current_in(view) {view.set_git_history_ref(Some(click_target.reference.clone()),cx);}
                        }))
                        .context_menu(Self::kit_git_graph_ref_menu(cx.entity().downgrade(),target)).into_any_element()
                }).collect::<Vec<_>>()
            })).track_scroll(&self.git_sidebar_tag_scroll).h(px(26. * count.min(4) as f32)).w_full())
            .into_any_element()
    }

    /// Ref overflow is populated only on opening its menu. A submenu for
    /// each bounded page keeps thousands of refs accessible without an eager
    /// menu per ref during normal Graph rendering.
    pub(super) fn kit_git_graph_ref_overflow_menu(
        owner: gpui::WeakEntity<Self>, commit_oid: String, labels: Vec<String>, generation: u64, request: u64,
    ) -> impl Fn(gpui_kit::component::menu::PopupMenu, &mut Window, &mut Context<gpui_kit::component::menu::PopupMenu>)
        -> gpui_kit::component::menu::PopupMenu + 'static
    {
        let labels = Arc::new(labels);
        move |mut menu, window, cx| {
            let targets = owner.upgrade().map(|entity| {
                let view = entity.read(cx);
                if view.workspace_generation != generation || view.git_history_request != request || view.git_history_loading {
                    return Vec::new();
                }
                labels.iter().filter_map(|label| GraphRefTarget::from_label(view,label,&commit_oid)).collect::<Vec<_>>()
            }).unwrap_or_default();
            if targets.is_empty() { return menu.label("Refs changed; refresh Graph"); }
            menu = menu.label(format!("{} references",targets.len()));
            // Submenus group large collections into manageable, scrollable pages.
            for (page, chunk) in targets.chunks(40).enumerate() {
                let chunk = chunk.to_vec();
                let page_owner = owner.clone();
                menu = menu.submenu(format!("Refs {}–{}",page*40+1,page*40+chunk.len()),window,cx, move |mut menu,window,cx| {
                    for target in &chunk {
                        let title = if target.is_tag() { format!("Tag: {}",target.name()) }
                            else if target.is_remote() { format!("Remote: {}",target.name()) }
                            else { format!("Local: {}",target.name()) };
                        let action = Self::kit_git_graph_ref_menu(page_owner.clone(),target.clone());
                        menu = menu.submenu(title,window,cx,action);
                    }
                    menu.scrollable(true).max_h(px(400.))
                });
            }
            menu.scrollable(true).max_h(px(400.))
        }
    }
}
