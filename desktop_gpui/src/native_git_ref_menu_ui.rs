//! Git Graph ref menus shared by commit badges and sidebar refs.
//! Every mutation requires an exact live snapshot and explicit Modal click.
use super::*;
use alera_gpui_desktop::git_actions::GitGraphRefMutation;

use gpui_kit::component::menu::PopupMenu;
use alera_gpui_desktop::git_graph_render::{graph_ref_overflow_ranges, GRAPH_REF_PAGE_SIZE};
use std::{cell::Cell, ops::Range, rc::Rc};

/// Kit 0.9 constructs submenus eagerly. A disabled placeholder is rendered
/// only once the submenu is active. Rebuild outside render, preserving Kit's
/// focus handle, parent/child linkage, dismissal and keyboard navigation.
fn lazy_overflow_submenu(
    menu: PopupMenu, cx: &mut Context<PopupMenu>,
    build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> PopupMenu {
    let pending=Rc::new(Cell::new(false));
    let build=Rc::new(build);
    let weak=cx.entity().downgrade();
    menu.item(PopupMenuItem::element(move |window,cx|{
        if !pending.replace(true) {
            let weak=weak.clone();
            let build=Rc::clone(&build);
            window.defer(cx,move |window,cx|{
                let _=weak.update(cx,|menu,cx|{
                    menu.rebuild(window,cx,|menu,window,cx|build(menu,window,cx));
                });
            });
        }
        div().child("Loading references…")
    }).disabled(true)).scrollable(true).max_h(px(400.))
}

struct RefOverflowSource {
    owner: gpui::WeakEntity<Workbench>,
    commit_oid: String,
    labels: Arc<[String]>,
    start: usize,
    generation: u64,
    request: u64,
}

#[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
thread_local! {
    static OVERFLOW_BUILDS: Cell<(usize,usize)> = const { Cell::new((0,0)) };
}

#[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
pub(super) fn reset_overflow_builds() { OVERFLOW_BUILDS.with(|count|count.set((0,0))); }
#[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
pub(super) fn overflow_builds() -> (usize,usize) { OVERFLOW_BUILDS.with(Cell::get) }

impl RefOverflowSource {
    fn current_in(&self,view:&Workbench)->bool {
        view.workspace_generation==self.generation && view.graph_request_live(self.request)
    }

    fn locale(&self,cx:&App)->alera_gpui_desktop::native_i18n::UiLocale {
        self.owner.upgrade().map(|view|view.read(cx).settings_menu_locale).unwrap_or(alera_gpui_desktop::native_i18n::UiLocale::English)
    }

    fn live(&self,cx:&App)->bool {
        self.owner.upgrade().is_some_and(|entity|self.current_in(entity.read(cx)))
    }

    fn range_headers(self:&Rc<Self>,mut menu:PopupMenu,range:Range<usize>,window:&mut Window,cx:&mut Context<PopupMenu>)->PopupMenu{
        for group in graph_ref_overflow_ranges(range) {
            let title=format!("{} {}-{}",tr(self.locale(cx),"References"),group.start-self.start+1,group.end-self.start);
            let source=Rc::clone(self);
            menu=menu.submenu(title,window,cx,move |menu,_,cx|{
                let source=Rc::clone(&source);
                let group=group.clone();
                lazy_overflow_submenu(menu,cx,move |menu,window,cx|source.build_range(menu,group.clone(),window,cx))
            });
        }
        menu.scrollable(true).max_h(px(400.))
    }

    fn build_range(self:&Rc<Self>,mut menu:PopupMenu,range:Range<usize>,window:&mut Window,cx:&mut Context<PopupMenu>)->PopupMenu{
        if !self.live(cx){return menu.label(tr(self.locale(cx),"References changed; reopen this menu"));}
        if range.len()>GRAPH_REF_PAGE_SIZE{return self.range_headers(menu,range,window,cx);}
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        OVERFLOW_BUILDS.with(|count|{let (pages,actions)=count.get();count.set((pages+1,actions));});
        for index in range {
            let Some(label)=self.labels.get(index)else{continue;};
            let title=if let Some(name)=label.strip_prefix("refs/tags/"){format!("{} · {name}",tr(self.locale(cx),"Tag"))}
                else if let Some(name)=label.strip_prefix("refs/remotes/"){format!("{} · {name}",tr(self.locale(cx),"Remote"))}
                else{format!("{} · {}",tr(self.locale(cx),"Local"),label.strip_prefix("refs/heads/").unwrap_or(label))};
            let source=Rc::clone(self);
            menu=menu.submenu(title,window,cx,move |menu,_,cx|{
                let source=Rc::clone(&source);
                lazy_overflow_submenu(menu,cx,move |menu,window,cx|{
                    let target=source.owner.upgrade().and_then(|entity|{
                        let view=entity.read(cx);
                        if !source.current_in(view){return None;}
                        GraphRefTarget::from_label(view,source.request,source.labels.get(index)?,&source.commit_oid)
                            .filter(|target|target.current_in(view))
                    });
                    let Some(target)=target else{return menu.label(tr(source.locale(cx),"References changed; reopen this menu"));};
                    #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                    OVERFLOW_BUILDS.with(|count|{let (pages,actions)=count.get();count.set((pages,actions+1));});
                    (Workbench::kit_git_graph_ref_menu(source.owner.clone(),target,source.locale(cx)))(menu,window,cx)
                })
            });
        }
        menu.scrollable(true).max_h(px(400.))
    }
}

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
    current_head: Option<String>,
    upstream: bool,
    commit: GraphCommitTarget,
}

impl GraphRefTarget {
    fn new(view: &Workbench, request: u64, reference: String, object_oid: String, commit_oid: String) -> Self {
        let mut commit = GraphCommitTarget::commit(view, request, commit_oid.clone(), reference.clone());
        commit.source.reference = Some((reference.clone(), object_oid.clone()));
        let history = view.graph_history(request);
        Self {
            upstream: history.and_then(|history| history.tracking.as_ref()).is_some_and(|tracking| tracking.upstream_ref == reference),
            current_head: view.graph_head(request),
            generation: view.workspace_generation, history_request: request,
            scope: view.graph_scope(request),
            current: false, has_worktree: false, favorite: false,
            reference, object_oid, commit_oid, commit,
        }
    }

    pub(super) fn branch(view: &Workbench, request: u64, row: &GitBranchRow) -> Self {
        let mut target = Self::new(view, request,
            format!("refs/{}/{}", if row.remote { "remotes" } else { "heads" }, row.name),
            row.oid.clone(), row.oid.clone());
        target.current = row.current;
        target.has_worktree = !row.remote && target.scope.is_none()
            && view.worktrees.iter().any(|entry| entry.branch.as_deref() == Some(row.name.as_str()));
        target.favorite = view.graph_favorites_for(request).contains(&target.favorite_key());
        target
    }

    pub(super) fn from_label(view: &Workbench, request: u64, label: &str, commit_oid: &str) -> Option<Self> {
        let history = view.graph_history(request)?;
        if let Some(name) = label.strip_prefix("refs/tags/") {
            let row = view.exact_git_ref_lookup(history).tag(history, name, commit_oid)?;
            return Some(Self::new(view, request, format!("refs/tags/{}", row.name), row.object_oid.clone(), row.oid.clone()));
        }
        let (name, remote) = if let Some(name) = label.strip_prefix("refs/remotes/") { (name, true) }
            else { (label.strip_prefix("refs/heads/").unwrap_or(label), false) };
        let row = view.exact_git_ref_lookup(history).branch(history, name, remote, commit_oid)?;
        Some(Self::branch(view, request, row))
    }

    pub(super) fn commit_target(&self) -> GraphCommitTarget { self.commit.clone() }
    pub(super) fn request(&self) -> u64 { self.history_request }
    pub(super) fn reference(&self) -> &str { &self.reference }
    pub(super) fn current_head_name(&self) -> Option<String> { self.current_head.clone() }
    pub(super) fn is_upstream(&self) -> bool { self.upstream }
    pub(super) fn is_favorite(&self) -> bool { self.favorite }
    pub(super) fn has_worktree(&self) -> bool { self.has_worktree }

    pub(super) fn is_current_branch(&self) -> bool {
        self.current && !self.is_remote() && !self.is_tag()
    }

    pub(super) fn name(&self) -> &str {
        self.reference.strip_prefix("refs/heads/")
            .or_else(|| self.reference.strip_prefix("refs/remotes/"))
            .or_else(|| self.reference.strip_prefix("refs/tags/"))
            .unwrap_or(&self.reference)
    }
    pub(super) fn is_tag(&self) -> bool { self.reference.starts_with("refs/tags/") }
    pub(super) fn is_remote(&self) -> bool { self.reference.starts_with("refs/remotes/") }
    pub(super) fn favorite_key(&self) -> String {
        if self.is_remote() { self.reference.clone() } else { self.name().to_owned() }
    }
    pub(super) fn current_in(&self, view: &Workbench) -> bool {
        if view.workspace_generation != self.generation || !view.graph_request_live(self.history_request)
            || view.graph_scope(self.history_request) != self.scope {
            return false;
        }
        let Some(history) = view.graph_history(self.history_request) else { return false; };
        if self.is_tag() {
            history.tags.iter().any(|tag| tag.name == self.name() && tag.oid == self.commit_oid && tag.object_oid == self.object_oid)
        } else {
            history.branches.iter().any(|row| row.name == self.name() && row.remote == self.is_remote()
                && row.oid == self.object_oid && row.current == self.current)
        }
    }
}

impl Workbench {
    /// Open the files that differ between the checked-out branch and this one.
    pub(super) fn compare_graph_ref_with_current(&mut self, target: &GraphRefTarget, cx: &mut Context<Self>) {
        let Some(head) = target.current_head_name().filter(|_| !target.current && !target.is_tag() && target.current_in(self)) else { return; };
        self.start_branch_range_tab(format!("refs/heads/{head}"), target.reference.clone(), target.scope.clone(), None, cx);
    }

    #[cfg_attr(not(all(feature = "workbench-graph-smoke", debug_assertions)), allow(dead_code))]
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
}


impl Workbench {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn sidebar_git_ref_projection(&mut self, tab: GitGraphRefTab, filter: &str) -> Option<Arc<GitRefProjection>> {
        let Some(history) = self.git_history.as_ref().filter(|_| self.git_history_sidebar_open) else {
            self.git_sidebar_ref_projection = None;
            return None;
        };
        if self.git_sidebar_ref_projection.as_ref().is_none_or(|cache| !cache.matches(history, tab, filter)) {
            self.git_sidebar_ref_projection = Some(Arc::new(GitRefProjection::new(history, tab, filter)));
        }
        self.git_sidebar_ref_projection.clone()
    }

    /// Only range headers are allocated when the overflow opens. The Kit
    /// eagerly invokes submenu builders, so their real contents are supplied
    /// by a one-shot render callback when the submenu becomes visible.
    pub(super) fn kit_git_graph_ref_overflow_menu(
        owner: gpui::WeakEntity<Self>, commit_oid: String, labels: Arc<[String]>, start: usize, generation: u64, request: u64,
    ) -> impl Fn(gpui_kit::component::menu::PopupMenu, &mut Window, &mut Context<gpui_kit::component::menu::PopupMenu>)
        -> gpui_kit::component::menu::PopupMenu + 'static
    {
        let source=Rc::new(RefOverflowSource{owner,commit_oid,labels,start,generation,request});
        move |menu,window,cx|{
            if !source.live(cx){return menu.label(tr(source.locale(cx),"References changed; reopen this menu"));}
            let range=source.start.min(source.labels.len())..source.labels.len();
            let menu=menu.label(format!("{} · {}",tr(source.locale(cx),"References"),range.len()));
            source.range_headers(menu,range,window,cx)
        }
    }
}
