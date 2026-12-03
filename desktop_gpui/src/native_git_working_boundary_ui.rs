//! Working tree boundary row; not part of commit topology or history paging.
use super::*;
use std::{cell::{Cell,RefCell},rc::Rc};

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
    fn allows(self,operation:GitGraphWorkingOperation)->bool {
        !self.truncated && self.conflicts==0 && match operation {
            GitGraphWorkingOperation::Stash=>self.staged+self.unstaged>0,
            GitGraphWorkingOperation::DiscardUnstaged=>self.unstaged>0,
            GitGraphWorkingOperation::Commit=>self.staged>0,
        }
    }
    fn summary(self)->String {
        let mut parts=Vec::new();
        for (count,label) in [(self.staged,"staged"),(self.unstaged,"unstaged"),(self.untracked,"untracked"),(self.conflicts,"conflicts")] {
            if count>0 {parts.push(format!("{count} {label}"));}
        }
        if self.truncated {parts.push("partial status".into());}
        parts.join(" · ")
    }
}

fn shows_working_boundary(options:&GitHistoryOptions,branch:&str,filter:&str)->bool {
    options.shows_current_worktree(branch,filter)
}

impl Workbench {
    fn kit_graph_working_menu(
        owner:gpui::WeakEntity<Self>,generation:u64,request:u64,counts:WorkingCounts,busy:bool,
    ) -> impl Fn(gpui_kit::component::menu::PopupMenu,&mut Window,&mut Context<gpui_kit::component::menu::PopupMenu>)->gpui_kit::component::menu::PopupMenu+Clone+'static {
        move |mut menu,_,_| {
            let panel_owner=owner.clone();
            menu=menu.item(PopupMenuItem::new("Open Source Control").on_click(move |_,_,cx|{
                let _=panel_owner.update(cx,|view,cx|{
                    if view.workspace_generation==generation && view.git_history_request==request {
                        view.right_sidebar_view=RightSidebarView::Git;
                        view.right_sidebar_visible=true;
                        view.save_sidebar_layout(cx);
                        cx.notify();
                    }
                });
            })).separator();
            for operation in [GitGraphWorkingOperation::Stash,GitGraphWorkingOperation::DiscardUnstaged,GitGraphWorkingOperation::Commit] {
                let owner=owner.clone();
                let enabled=!busy && counts.allows(operation);
                menu=menu.item(PopupMenuItem::new(format!("{}…",operation.label())).disabled(!enabled).on_click(move |_,window,cx|{
                    if !enabled{return;}
                    let owner=owner.clone();
                    window.defer(cx,move |window,cx|{
                        let _=owner.update(cx,|view,cx|{
                            if view.workspace_generation==generation && view.git_history_request==request && !view.git_loading && !view.git_history_loading
                                && view.git_snapshot.as_ref().is_some_and(|snapshot|view.git_history_options.shows_current_worktree(&snapshot.branch,view.git_graph_search_input.read(cx).query())) {
                                view.open_graph_working_review(operation,window,cx);
                            }
                        });
                    });
                }));
            }
            menu
        }
    }

    /// A boundary is a display-only marker on an existing commit's lane.
    /// Its menu is shared with the Working Tree row, never the commit menu.
    pub(super) fn render_graph_tracking_boundary(&mut self,boundary:&GitGraphBoundary,topology:Option<Arc<alera_gpui_desktop::git_graph_layout::GraphLaneRow>>,rail:native_git_graph_ui::GraphRailViewport,sidebar:bool,interactive:bool,cx:&mut Context<Self>)->gpui::AnyElement {
        let generation=self.workspace_generation;
        let request=self.git_history_request;
        let snapshot=self.git_snapshot.as_ref().filter(|_|!self.git_loading);
        let counts=snapshot.map(WorkingCounts::from_snapshot).unwrap_or_default();
        let busy=self.git_action_busy || snapshot.is_none();
        let incoming=boundary.kind==GitGraphBoundaryKind::Incoming;
        let (row_id,menu_id)=match (sidebar,incoming) {
            (false,true)=>("git-center-incoming-boundary","git-center-incoming-menu"),
            (false,false)=>("git-center-outgoing-boundary","git-center-outgoing-menu"),
            (true,true)=>("git-sidebar-incoming-boundary","git-sidebar-incoming-menu"),
            (true,false)=>("git-sidebar-outgoing-boundary","git-sidebar-outgoing-menu"),
        };
        let menu=Self::kit_graph_working_menu(cx.entity().downgrade(),generation,request,counts,busy);
        let dropdown=menu.clone();
        let reference=boundary.reference.strip_prefix("refs/remotes/").or_else(||boundary.reference.strip_prefix("refs/heads/")).unwrap_or(&boundary.reference);
        let detail=format!("{} commit(s) · {reference}",boundary.count);
        let color=if incoming {native_git_graph_ui::REF_REMOTE_COLOR}else{native_git_graph_ui::REF_LOCAL_COLOR};
        let height=if sidebar{44.}else{28.};
        let row=div().id(row_id).h(px(height)).w_full().min_w_0().flex().items_center().gap_1()
            .pl_2().pr(px(if sidebar{6.}else{12.})).bg(rgb(PANEL)).when(interactive,|row|row.cursor_pointer().hover(|style|style.bg(rgb(ELEVATED))))
            .child(native_git_graph_ui::graph_tracking_lane(topology,rail,incoming,height))
            .child(div().flex_1().min_w_0().flex().items_center().gap_1().overflow_hidden()
                .child(icon(if incoming{UiIcon::GitPull}else{UiIcon::GitPush},12.,color))
                .child(div().min_w_0().truncate().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(color)).child(boundary.label()))
                .child(div().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).child(detail)))
            .when(!interactive,|row|row.child(Button::new(menu_id).icon(IconName::Ellipsis).small().ghost().disabled(true)));
        if !interactive{return row.into_any_element();}
        row.child(Button::new(menu_id).icon(IconName::Ellipsis).small().ghost().tooltip("Working tree actions (local tracking refs)").dropdown_menu(dropdown))
            .on_click(cx.listener(move |view,_,_,cx|{
                if view.workspace_generation==generation && view.git_history_request==request && !view.git_history_loading {
                    view.right_sidebar_view=RightSidebarView::Git;
                    view.right_sidebar_visible=true;
                    view.save_sidebar_layout(cx);
                    cx.notify();
                }
            }))
            .context_menu(menu).into_any_element()
    }

    pub(super) fn render_graph_working_boundary(&mut self,filter:&str,rail:native_git_graph_ui::GraphRailViewport,sidebar:bool,cx:&mut Context<Self>)->Option<gpui::AnyElement>{
        let snapshot=self.git_snapshot.as_ref()?;
        if self.git_loading || self.git_history_loading || !shows_working_boundary(&self.git_history_options,&snapshot.branch,filter) {return None;}
        let counts=WorkingCounts::from_snapshot(snapshot);
        if !counts.has_changes(){return None;}
        let generation=self.workspace_generation;
        let request=self.git_history_request;
        let menu=Self::kit_graph_working_menu(cx.entity().downgrade(),generation,request,counts,self.git_action_busy);
        let dropdown=menu.clone();
        let (row_id,menu_id)=if sidebar{("git-sidebar-working-boundary","git-sidebar-working-menu")}else{("git-graph-working-boundary","git-graph-working-menu")};
        let row=div().id(row_id).h(px(28.)).w_full().min_w_0().flex().items_center().gap_1()
            .pl_2().pr(px(if sidebar{6.}else{12.}))
            .bg(rgb(ELEVATED)).border_b_1().border_color(rgb(BORDER)).cursor_pointer()
            .hover(|style|style.bg(rgb(ACTIVE)))
            .child(div().w(px(rail.width)).flex_shrink_0().flex().items_center()
                .child(icon(UiIcon::Edit,14.,MUTED)))
            .child(div().flex_1().min_w_0().flex().items_center().gap_2()
                .child(div().min_w_0().truncate().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("Uncommitted Changes"))
                .child(div().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).child(counts.summary())))
            .child(Button::new(menu_id).icon(IconName::Ellipsis).small().ghost().tooltip("Working tree actions").dropdown_menu(dropdown))
            .on_click(cx.listener(move |view,_,_,cx|{
                if view.workspace_generation==generation && view.git_history_request==request && !view.git_loading {
                    view.right_sidebar_view=RightSidebarView::Git;
                    view.right_sidebar_visible=true;
                    view.save_sidebar_layout(cx);
                    view.open_git_all_changes_diff(cx);
                }
            }))
            .context_menu(menu);
        Some(row.into_any_element())
    }

    pub(super) fn open_graph_working_review(&mut self,operation:GitGraphWorkingOperation,window:&mut Window,cx:&mut Context<Self>){
        if window.has_active_dialog(cx) || self.git_action_busy || self.editor_dirty(cx) {
            self.git_action_status="Save unsaved editor buffers and finish the current Git operation first".into();cx.notify();return;
        }
        let generation=self.workspace_generation;
        let request=self.git_action_request;
        let history_request=self.git_history_request;
        let root=self.model.root().to_path_buf();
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
                if complete_armed.get() && view.workspace_generation==generation && view.git_action_request==request && view.git_history_request==history_request {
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
                view.workspace_generation==generation && view.git_action_request==request && view.git_history_request==history_request && !view.git_action_busy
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
            dialog.title(operation.label()).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move |_,window,cx|{
                    if cancel_input.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx))){return false;}
                    cancel_armed.set(false);true
                }).on_close(move |_,_,_|close_armed.set(false))
                .child(div().flex().flex_col().gap_3().p_2()
                    .child(div().text_sm().child(detail))
                    .when(!paths.is_empty(),|body|body.child(div().id("graph-working-review-files").max_h(px(148.)).overflow_y_scroll().flex().flex_col().gap_1()
                        .children(paths.into_iter().enumerate().map(|(index,path)|div().id(("graph-working-review-file",index)).text_xs().text_color(rgb(MUTED)).child(path)))))
                    .child(div().text_sm().child(warning))
                    .when_some(input.clone(),|body,input|body.child(div().flex().flex_col().gap_1().child(div().text_xs().text_color(rgb(MUTED)).child("Commit message")).child(input)))
                    .child(div().flex().justify_end().gap_2()
                        .child(native_components::graph_review_action("working-cancel",true,native_components::action_button("graph-working-cancel","Cancel",false,false).on_click(move |_,window,cx|{
                            if footer_input.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx))){return;}
                            footer_cancel.set(false);window.close_dialog(cx);
                        })))
                        .child(native_components::graph_review_action("working-confirm",ready && valid_message,native_components::action_button("graph-working-confirm",operation.label(),operation!=GitGraphWorkingOperation::DiscardUnstaged,operation==GitGraphWorkingOperation::DiscardUnstaged)
                            .on_click(move |_,window,cx|{
                                if !ready || !valid_message || !submit_armed.get() {return;}
                                if submit_input.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx)) || input.read(cx).query()!=message){return;}
                                let Some(Ok(plan))=reviewed.clone() else{return;};
                                if !submit_armed.replace(false){return;}
                                let _=submit_owner.update(cx,|view,cx|{
                                    if view.workspace_generation==generation && view.git_action_request==request && view.git_history_request==history_request && !view.git_action_busy {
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
    fn boundary_actions_respect_staged_untracked_conflicts_and_truncation(){
        let mut counts=WorkingCounts{untracked:2,..Default::default()};
        assert!(counts.has_changes());
        for operation in [GitGraphWorkingOperation::Stash,GitGraphWorkingOperation::Commit,GitGraphWorkingOperation::DiscardUnstaged]{assert!(!counts.allows(operation));}
        counts.staged=1;
        assert!(counts.allows(GitGraphWorkingOperation::Commit));
        assert!(!counts.allows(GitGraphWorkingOperation::DiscardUnstaged));
        counts.unstaged=1;
        assert!(counts.allows(GitGraphWorkingOperation::DiscardUnstaged));
        counts.conflicts=1;
        assert!(!counts.allows(GitGraphWorkingOperation::Stash));
        counts.conflicts=0;counts.truncated=true;
        assert!(!counts.allows(GitGraphWorkingOperation::Commit));
    }
}
