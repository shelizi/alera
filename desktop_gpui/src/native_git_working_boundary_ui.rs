//! Working tree boundary row; not part of commit topology or history paging.
use super::*;
use std::{cell::{Cell,RefCell},rc::Rc};

const WORKING_BOUNDARY_HEIGHT: f32 = 28.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WorkingCounts {
    staged:usize,
    unstaged:usize,
    untracked:usize,
    conflicts:usize,
    truncated:bool,
}

impl WorkingCounts {
    fn from_snapshot(snapshot:&GitSnapshot)->Self {
        let mut counts=Self{truncated:snapshot.truncated,..Default::default()};
        for row in snapshot.visible_rows("") {
            match row.area {
                GitChangeArea::Staged=>counts.staged+=1,
                GitChangeArea::Changes=>counts.unstaged+=1,
                GitChangeArea::Untracked=>counts.untracked+=1,
                GitChangeArea::Conflicts=>counts.conflicts+=1,
            }
        }
        counts
    }
    fn has_changes(self)->bool {self.staged+self.unstaged+self.untracked+self.conflicts>0}
    fn can_discard(self)->bool {self.conflicts==0 && self.has_changes()}
    fn can_stash(self)->bool {self.conflicts==0 && self.staged+self.unstaged>0}
    fn summary(self,locale:alera_gpui_desktop::native_i18n::UiLocale)->String {
        let mut parts=Vec::new();
        for (count,label) in [(self.staged,"Staged"),(self.unstaged,"Unstaged"),(self.untracked,"Untracked"),(self.conflicts,"Conflicts")] {
            if count>0 {parts.push(format!("{} {count}",tr(locale,label)));}
        }
        if self.truncated {parts.push(tr(locale,"Partial"));}
        parts.join(" · ")
    }
}

fn shows_working_boundary(options:&GitHistoryOptions,branch:&str,filter:&str)->bool {
    options.shows_current_worktree(branch,filter)
}

impl Workbench {
    fn working_boundary_request_live(&self, request: u64) -> bool {
        self.git_history_open
            && (!self.git_history_loading || self.git_history_background_loading)
            && (self.git_history_request == request
                || self.git_graph_render_cache.as_ref().is_some_and(|cache| {
                    cache.history_request == request
                        && cache.retains_perspective(
                            self.workspace_generation,
                            &self.git_history_options,
                        )
                }))
    }

    pub(super) fn open_all_changes_from_graph_boundary(
        &mut self,
        generation: u64,
        request: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.workspace_generation != generation
            || !self.working_boundary_request_live(request)
            || self.git_loading
            || self.git_error.is_some()
        {
            return false;
        }
        self.right_sidebar_view = RightSidebarView::Git;
        self.right_sidebar_visible = true;
        self.save_sidebar_layout(cx);
        self.open_git_all_changes_diff(cx);
        true
    }

    pub(super) fn preserve_graph_scroll_for_working_boundary_change(
        &self,
        next: &GitSnapshot,
        filter: &str,
    ) {
        if !self.git_history_open || !self.git_graph_center_open {
            return;
        }
        let Some(previous) = self.git_snapshot.as_ref() else {
            return;
        };
        let visible = |snapshot: &GitSnapshot| {
            shows_working_boundary(&self.git_history_options, &snapshot.branch, filter)
                && WorkingCounts::from_snapshot(snapshot).has_changes()
        };
        let previous_visible = visible(previous);
        let next_visible = visible(next);
        if previous_visible == next_visible {
            return;
        }

        let delta = if next_visible {
            WORKING_BOUNDARY_HEIGHT
        } else {
            -WORKING_BOUNDARY_HEIGHT
        };
        let mut state = self.git_center_graph_scroll.0.borrow_mut();
        if state.deferred_scroll_to_item.is_some()
            || state.y_flipped
            || state.last_item_size.is_none()
        {
            return;
        }
        let offset = state.base_handle.offset();
        let top = -f32::from(offset.y);
        if !top.is_finite() {
            return;
        }
        let max_top = (f32::from(state.base_handle.max_offset().y) + delta).max(0.);
        let next_top = (top + delta).clamp(0., max_top);
        state
            .base_handle
            .set_offset(gpui::point(offset.x, px(-next_top)));
    }

    fn boundary_menu(&self,request:u64,cx:&mut Context<Self>)->impl Fn(gpui_kit::component::menu::PopupMenu,&mut Window,&mut Context<gpui_kit::component::menu::PopupMenu>)->gpui_kit::component::menu::PopupMenu+Clone+'static {
        let counts=self.git_snapshot.as_ref().map(WorkingCounts::from_snapshot).unwrap_or_default();
        let free=!self.git_action_busy && self.graph_scope(request)==self.git_scope();
        let target=GraphCommitTarget::commit(self,request,String::new(),String::new());
        Self::kit_git_graph_boundary_menu(cx.entity().downgrade(),target,free && counts.can_discard(),free && counts.can_stash(),self.settings_menu_locale)
    }

    /// A boundary is a display-only marker on an existing commit's lane.
    /// Its menu is shared with the Working Tree row, never the commit menu.
    pub(super) fn render_graph_tracking_boundary(&mut self,boundary:&GitGraphBoundary,topology:Option<Arc<alera_gpui_desktop::git_graph_layout::GraphLaneRow>>,rail:native_git_graph_ui::GraphRailViewport,request:u64,interactive:bool,cx:&mut Context<Self>)->gpui::AnyElement {
        let locale=self.settings_menu_locale;
        let sidebar=native_git_history_sidebar::is_sidebar_request(request);
        let incoming=boundary.kind==GitGraphBoundaryKind::Incoming;
        let row_id=match (sidebar,incoming) {
            (false,true)=>"git-center-incoming-boundary",
            (false,false)=>"git-center-outgoing-boundary",
            (true,true)=>"git-sidebar-incoming-boundary",
            (true,false)=>"git-sidebar-outgoing-boundary",
        };
        let row=div().id(row_id).h(px(28.)).w_full().min_w_0().flex().items_center().gap(px(4.))
            .pl(px(8.)).pr(px(if sidebar{6.}else{12.}))
            .child(native_git_graph_ui::graph_tracking_lane(topology,rail,incoming,28.))
            // Classic keeps the space of the chevron so the text lines up.
            .when(sidebar,|row|row.child(div().w(px(14.)).flex_shrink_0()))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(rgb(MUTED)).child(tr(locale,boundary.label())));
        if !interactive || self.read_only_view {return row.into_any_element();}
        let menu=self.boundary_menu(request,cx);
        let dropdown=menu.clone();
        row.when(sidebar,|row|row.child(Button::new((row_id,1usize)).ghost().compact().w(px(30.)).h(px(26.)).p_0().flex_shrink_0()
                .tooltip(tr(locale,"Commit Actions")).child(icon(UiIcon::More,16.,MUTED)).dropdown_menu(dropdown)
                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                    view.native_popup_menu_open = *open;
                    cx.notify();
                }))))
            .hover(|style|style.bg(rgb(ELEVATED)))
            .context_menu(menu).into_any_element()
    }

    pub(super) fn render_graph_working_boundary(&mut self,filter:&str,rail:native_git_graph_ui::GraphRailViewport,sidebar:bool,cx:&mut Context<Self>)->Option<gpui::AnyElement>{
        let snapshot=self.git_snapshot.as_ref()?;
        if !shows_working_boundary(&self.git_history_options,&snapshot.branch,filter) {return None;}
        let counts=WorkingCounts::from_snapshot(snapshot);
        if !counts.has_changes(){return None;}
        let generation=self.workspace_generation;
        let request=self.git_history_request;
        let refreshing=self.git_loading
            || self.git_history_loading && !self.git_history_background_loading
            || self.git_error.is_some();
        let menu=self.boundary_menu(request,cx);
        let read_only=self.read_only_view;
        let locale=self.settings_menu_locale;
        let dropdown=menu.clone();
        let (row_id,menu_id)=if sidebar{("git-sidebar-working-boundary","git-sidebar-working-menu")}else{("git-graph-working-boundary","git-graph-working-menu")};
        let row=div().id(row_id).h(px(WORKING_BOUNDARY_HEIGHT)).w_full().min_w_0().flex().items_center().gap_1()
            .pl_2().pr(px(if sidebar{6.}else{12.}))
            .bg(rgb(ELEVATED)).border_b_1().border_color(rgb(BORDER))
            .when(!refreshing,|row|row.cursor_pointer().hover(|style|style.bg(rgb(ACTIVE))))
            .child(div().w(px(rail.width)).flex_shrink_0().flex().items_center()
                .child(icon(UiIcon::Edit,14.,MUTED)))
            .child(div().flex_1().min_w_0().flex().items_center().gap_2()
                .child(div().min_w_0().truncate().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale,"Uncommitted Changes")))
                .child(div().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).child(counts.summary(locale))))
            .when(!read_only,|row|row.child(Button::new(menu_id).icon(IconName::Ellipsis).small().ghost().disabled(refreshing).tooltip(tr(locale,"Commit Actions")).dropdown_menu(dropdown)
                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                    view.native_popup_menu_open = *open;
                    cx.notify();
                }))))
            .on_click(cx.listener(move |view,_,_,cx|{
                view.open_all_changes_from_graph_boundary(generation,request,cx);
            }));
        Some(if read_only || refreshing {row.into_any_element()}else{row.context_menu(menu).into_any_element()})
    }

    #[cfg_attr(not(all(feature = "workbench-graph-smoke", debug_assertions)), allow(dead_code))]
    pub(super) fn open_graph_working_review(&mut self,operation:GitGraphWorkingOperation,window:&mut Window,cx:&mut Context<Self>){
        let locale = self.settings_menu_locale;
        if window.has_active_dialog(cx) || self.git_action_busy || self.editor_dirty(cx) {
            self.git_action_status="Save unsaved editor buffers and finish the current Git operation first".into();cx.notify();return;
        }
        let generation=self.workspace_generation;
        let request=self.git_action_request;
        let history_request=self.git_history_request;
        let root=self.git_root().to_path_buf();
        let input=if operation==GitGraphWorkingOperation::Commit {
            let input=cx.new(|cx|QuickOpenInput::git_commit_message(cx));
            let initial=self.git_commit_input.read(cx).query().to_owned();
            input.update(cx,|input,cx|input.set_query(&initial,cx));
            cx.observe(&input,|_:&mut Workbench,_,cx|cx.notify()).detach();
            Some(input)
        }else{None};
        let armed=Rc::new(Cell::new(true));
        let review:Rc<RefCell<Option<Result<GitGraphWorkingPlan,String>>>>=Rc::new(RefCell::new(None));
        let completion=review.clone();
        let complete_armed=armed.clone();
        cx.spawn(async move |owner,cx|{
            let result=cx.background_spawn(async move{GitActions::open(&root)?.preview_graph_working(operation)}).await;
            owner.update(cx,|view,cx|{
                if complete_armed.get() && view.workspace_generation==generation && view.git_action_request==request && view.working_boundary_request_live(history_request) {
                    *completion.borrow_mut()=Some(result);cx.notify();
                }
            }).ok();
        }).detach();
        let owner=cx.entity().downgrade();
        let first_focus=Cell::new(true);
        window.open_dialog(cx,move |dialog,window,cx|{
            if first_focus.replace(false) {if let Some(input)=input.as_ref(){window.focus(&input.read(cx).focus_handle(cx),cx);}}
            let current=armed.get() && owner.upgrade().is_some_and(|entity|{
                let view=entity.read(cx);
                view.workspace_generation==generation && view.git_action_request==request && view.working_boundary_request_live(history_request) && !view.git_action_busy
            });
            let reviewed=review.borrow().clone();
            let message=input.as_ref().map(|input|input.read(cx).query().to_owned()).unwrap_or_default();
            let valid_message=input.is_none() || (!message.trim().is_empty() && message.len()<=4096);
            let (detail,paths,ready)=match &reviewed {
                Some(Ok(plan)) if current=>(format!("{} · {} · {} reviewed file(s)",plan.head_ref,&plan.head_oid[..8],plan.files.len()),plan.files.iter().map(|file|file.path.to_string_lossy().into_owned()).collect::<Vec<_>>(),true),
                Some(Err(error))=>(error.clone(),Vec::new(),false),
                _ if !current=>("Workspace or Git action changed. Close and reopen.".into(),Vec::new(),false),
                _=>("Checking exact HEAD, staged tree and working files…".into(),Vec::new(),false),
            };
            let warning=match operation {
                GitGraphWorkingOperation::Stash=>"Save reviewed staged and unstaged tracked changes to a recoverable stash. Untracked files remain untouched.",
                GitGraphWorkingOperation::DiscardUnstaged=>"Restore reviewed unstaged tracked files from the index. Staged changes and untracked files are preserved. Discarded edits cannot be recovered by Git.",
                GitGraphWorkingOperation::Commit=>"Commit only the reviewed staged tree. Unstaged edits and untracked files are not included. No push.",
            };
            let submit_owner=owner.clone();
            let submit_armed=armed.clone();
            let submit_input=input.clone();
            let cancel_input=input.clone();
            let footer_input=input.clone();
            let close_armed=armed.clone();
            let cancel_armed=armed.clone();
            let footer_cancel=armed.clone();
            let width=(f32::from(window.viewport_size().width)-48.).clamp(280.,560.);
            dialog.title(tr(locale, operation.label())).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move |_,window,cx|{
                    if cancel_input.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx))){return false;}
                    cancel_armed.set(false);true
                }).on_close(move |_,_,_|close_armed.set(false))
                .child(div().flex().flex_col().gap_3().p_2()
                    .child(div().text_sm().child(tr_message(locale, &detail)))
                    .when(!paths.is_empty(),|body|body.child(div().id("graph-working-review-files").max_h(px(148.)).overflow_y_scroll().flex().flex_col().gap_1()
                        .children(paths.into_iter().enumerate().map(|(index,path)|div().id(("graph-working-review-file",index)).text_xs().text_color(rgb(MUTED)).child(path)))))
                    .child(div().text_sm().child(tr(locale, warning)))
                    .when_some(input.clone(),|body,input|body.child(div().flex().flex_col().gap_1().child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Commit message"))).child(input)))
                    .child(div().flex().justify_end().gap_2()
                        .child(native_components::graph_review_action("working-cancel",true,native_components::action_button("graph-working-cancel",tr(locale, "Cancel"),false,false).on_click(move |_,window,cx|{
                            if footer_input.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx))){return;}
                            footer_cancel.set(false);window.close_dialog(cx);
                        })))
                        .child(native_components::graph_review_action("working-confirm",ready && valid_message,native_components::action_button("graph-working-confirm",tr(locale, operation.label()),operation!=GitGraphWorkingOperation::DiscardUnstaged,operation==GitGraphWorkingOperation::DiscardUnstaged)
                            .on_click(move |_,window,cx|{
                                if !ready || !valid_message || !submit_armed.get() {return;}
                                if submit_input.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx)) || input.read(cx).query()!=message){return;}
                                let Some(Ok(plan))=reviewed.clone() else{return;};
                                if !submit_armed.replace(false){return;}
                                let _=submit_owner.update(cx,|view,cx|{
                                    if view.workspace_generation==generation && view.git_action_request==request && view.working_boundary_request_live(history_request) && !view.git_action_busy {
                                        view.run_git_action(GitUiAction::GraphWorking(plan,message.clone()),cx);
                                    }
                                });
                                window.close_dialog(cx);
                            })))))
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_excludes_unrelated_refs_file_scopes_and_search(){
        let mut options=GitHistoryOptions::default();
        assert!(shows_working_boundary(&options,"main",""));
        options.selected_ref=Some("refs/remotes/origin/main".into());
        assert!(!shows_working_boundary(&options,"main",""));
        options.selected_ref=Some("refs/heads/main".into());
        assert!(shows_working_boundary(&options,"main",""));
        assert!(!shows_working_boundary(&options,"main","query"));
        options.file_path=Some("file".into());
        assert!(!shows_working_boundary(&options,"main",""));
        options.file_path=None;options.git_diff_root=Some("nested".into());
        assert!(!shows_working_boundary(&options,"main",""));
    }
    #[test]
    fn boundary_actions_respect_untracked_files_and_conflicts(){
        let mut counts=WorkingCounts{untracked:2,..Default::default()};
        assert!(counts.can_discard() && !counts.can_stash());
        counts.staged=1;
        assert!(counts.can_discard() && counts.can_stash());
        counts.conflicts=1;
        assert!(!counts.can_discard() && !counts.can_stash());
        assert!(!WorkingCounts::default().can_discard());
    }
}
