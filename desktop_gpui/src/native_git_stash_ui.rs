//! Classic stash picker with read-only staged/unstaged patch preview.
use super::*;
use alera_core::git::{git_stash_state, GitStashPreview, GitStashState};
use alera_gpui_desktop::git_stash_review::{StashRestoreMode, StashTarget};

#[derive(Clone)]
struct StashReviewRoute { root: PathBuf, request: u64 }

impl StashReviewRoute {
    fn current(&self, view: &Workbench, generation: u64) -> bool {
        view.workspace_generation == generation && !view.git_action_busy
            && view.git_root() == self.root && view.git_action_request == self.request
    }
}
use std::{cell::{Cell, RefCell}, rc::Rc};

fn patch_panel(locale: UiLocale, title: &'static str, id: &'static str, patch: &str, truncated: bool) -> impl IntoElement {
    let mut lines = patch.lines();
    let rows: Vec<_> = lines.by_ref().take(250).map(|line| {
        line.chars().take(1000).collect::<String>()
    }).collect();
    let clipped = truncated || lines.next().is_some() || patch.lines().any(|line| line.chars().count() > 1000);
    div().flex().flex_col().gap_1()
        .child(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale, title)))
        .child(div().id(id).max_h(px(120.)).overflow_y_scroll().flex().flex_col().p_2().bg(rgb(ACTIVE))
            .when(rows.is_empty(),|body|body.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "No changes"))))
            .children(rows.into_iter().map(|line| {
                let color = if line.starts_with('+') && !line.starts_with("+++") { AGENT_DONE }
                    else if line.starts_with('-') && !line.starts_with("---") { AGENT_BLOCKED }
                    else { TEXT };
                div().font_family("Consolas").text_xs().text_color(rgb(color)).child(line)
            })))
        .when(clipped,|body|body.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Preview limited; Git restores the entire selected stash."))))
}

impl Workbench {
    pub(super) fn open_git_stash_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        if self.git_action_busy || self.git_loading || window.has_active_dialog(cx) {return;}
        let route = StashReviewRoute { root: self.git_root().to_path_buf(), request: self.git_action_request };
        let generation = self.workspace_generation;
        let root_label = route.root.display().to_string();
        let armed = Rc::new(Cell::new(true));
        let listing: Rc<RefCell<Option<Result<GitStashState, String>>>> = Rc::new(RefCell::new(None));
        let selection: Rc<RefCell<Option<StashTarget>>> = Rc::new(RefCell::new(None));
        let preview: Rc<RefCell<Option<Result<GitStashPreview,String>>>> = Rc::new(RefCell::new(None));
        let preview_request = Rc::new(Cell::new(0u64));
        let submit_error: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let completion = listing.clone();
        let completion_armed = armed.clone();
        let list_route = route.clone();
        cx.spawn(async move |owner,cx| {
            let loader = list_route.clone();
            let result = cx.background_spawn(async move {git_stash_state(&loader.root).map_err(|error|error.to_string())}).await;
            owner.update(cx,|view,cx| {
                if completion_armed.get() && list_route.current(view, generation) {
                    *completion.borrow_mut()=Some(result);
                    cx.notify();
                }
            }).ok();
        }).detach();

        let owner = cx.entity().downgrade();
        window.open_dialog(cx,move |dialog,window,cx| {
            let current = armed.get() && owner.upgrade().is_some_and(|entity| {
                let view=entity.read(cx);
                route.current(view, generation)
            });
            let loaded=listing.borrow().clone();
            let selected=selection.borrow().clone();
            let patch=preview.borrow().clone();
            let state=loaded.as_ref().and_then(|result|result.as_ref().ok());
            let detail=match &loaded {
                _ if !current => "Workspace or Git operation changed. Close and reopen.".into(),
                Some(Ok(list))=>format!("{} · {} stash(es){}",list.branch.as_deref().unwrap_or("Detached HEAD"),list.items.len(),if list.truncated {" (first 100)"} else {""}),
                Some(Err(error))=>error.clone(),
                None=>"Loading local stash list…".into(),
            };
            let can_restore=current && selected.is_some()
                && patch.as_ref().is_some_and(|p|p.is_ok())
                && state.is_some_and(|list|!list.tracked_changes && !list.operation_in_progress && list.branch.is_some() && list.head_oid.is_some());
            let mut rows=div().id("stash-reviewed-list").max_h(px(156.)).overflow_y_scroll().flex().flex_col().gap_1();
            if let Some(list)=state {
                for (index,item) in list.items.iter().enumerate() {
                    let chosen=selected.as_ref().is_some_and(|target|target.oid==item.oid);
                    let target=StashTarget::from_listing(list,&item.oid).ok();
                    let pick_owner=owner.clone();
                    let pick_armed=armed.clone();
                    let pick_selection=selection.clone();
                    let pick_preview=preview.clone();
                    let pick_ticket=preview_request.clone();
                    let pick_error=submit_error.clone();
                    let pick_route=route.clone();
                    rows=rows.child(div().id(("stash-reviewed-item",index)).p_2().rounded_md()
                        .bg(rgb(if chosen { ACTIVE } else { PANEL })).cursor_pointer()
                        .child(div().flex().items_center().gap_2()
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!("stash@{{{index}}} · {}",item.oid.chars().take(8).collect::<String>()))))
                            .child(div().flex_1().min_w_0().truncate().text_sm().child(item.message.clone())))
                        .on_click(move |_,_,cx|{
                            if !current || !pick_armed.get(){return;}
                            let Some(target)=target.clone()else{return;};
                            let _=pick_owner.update(cx,|view,cx|{
                                if !pick_route.current(view, generation){return;}
                                let ticket=pick_ticket.get().wrapping_add(1);
                                pick_ticket.set(ticket);
                                *pick_selection.borrow_mut()=Some(target.clone());
                                *pick_preview.borrow_mut()=None;
                                *pick_error.borrow_mut()=None;
                                let complete=pick_preview.clone();
                                let complete_ticket=pick_ticket.clone();
                                let complete_armed=pick_armed.clone();
                                let root=pick_route.root.clone();
                                let completion_route=pick_route.clone();
                                cx.notify();
                                cx.spawn(async move |owner,cx|{
                                    let result=cx.background_spawn(async move{target.preview(&root)}).await;
                                    owner.update(cx,|view,cx|{
                                        if complete_armed.get() && complete_ticket.get()==ticket
                                            && completion_route.current(view, generation) {
                                            *complete.borrow_mut()=Some(result);
                                            cx.notify();
                                        }
                                    }).ok();
                                }).detach();
                            });
                        }));
                }
            }
            let selected_detail = selected.as_ref().map(|target|target.oid.clone()).unwrap_or_else(||"Select a stash to review its saved changes.".into());
            let preview_body=div().flex().flex_col().gap_2()
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &selected_detail)));
            let preview_body=match patch.as_ref(){
                Some(Ok(p))=>preview_body.child(patch_panel(locale, "Staged changes","stash-review-staged",&p.staged_patch,p.staged_truncated))
                    .child(patch_panel(locale, "Unstaged changes","stash-review-unstaged",&p.unstaged_patch,p.unstaged_truncated)),
                Some(Err(e))=>preview_body.child(div().text_xs().child(tr_message(locale, e))),
                None if selected.is_some()=>preview_body.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Loading selected stash preview…"))),
                None=>preview_body,
            };
            let warning=if state.is_some_and(|list|list.tracked_changes || list.operation_in_progress) {
                "Finish the current Git operation or save tracked edits before restoring. Preview remains available."
            } else {
                "Apply keeps the stash. Pop removes only the selected stash after successful apply. Both restore the saved index; conflicting changes may require resolution."
            };
            let cancel=armed.clone();
            let close=armed.clone();
            let footer_cancel=armed.clone();
            let mut actions=div().flex().justify_end().gap_2()
                .child(native_components::action_button("stash-review-cancel",tr(locale, "Cancel"),false,false)
                    .on_click(move |_,window,cx|{footer_cancel.set(false);window.close_dialog(cx);}));
            for (mode,id,label) in [(StashRestoreMode::Apply,"stash-review-apply","Apply"),(StashRestoreMode::Pop,"stash-review-pop","Pop")] {
                let submit=owner.clone();
                let submit_armed=armed.clone();
                let submit_selection=selection.clone();
                let submit_preview=preview.clone();
                let action_error=submit_error.clone();
                let captured=selected.clone();
                let submit_route=route.clone();
                actions=actions.child(native_components::graph_review_action(id,can_restore,
                    native_components::action_button(id,tr(locale, label),true,false).on_click(move |_,window,cx|{
                        if !can_restore || !submit_armed.get(){return;}
                        let Some(target)=captured.clone()else{return;};
                        if !submit_selection.borrow().as_ref().is_some_and(|current|current.oid==target.oid)
                            || !submit_preview.borrow().as_ref().is_some_and(|result|result.as_ref().is_ok_and(|p|p.oid==target.oid)){return;}
                        let mut accepted=false;
                        let _=submit.update(cx,|view,cx|{
                            if !submit_route.current(view, generation) { return; }
                            if view.editor_dirty(cx) {
                                *action_error.borrow_mut()=Some("Save unsaved editor buffers before restoring a stash.".into());
                                cx.notify();
                                return;
                            }
                            if submit_armed.replace(false) {
                                view.run_git_action(GitUiAction::StashReviewed(target,mode),cx);
                                accepted=true;
                            }
                        });
                        if accepted{window.close_dialog(cx);}
                    })));
            }
            let width=(f32::from(window.viewport_size().width)-48.).clamp(280.,680.);
            dialog.title(tr(locale, "Restore Stash")).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move |_,_,_|{cancel.set(false);true})
                .on_close(move |_,_,_|close.set(false))
                .child(div().p_2().flex().flex_col().gap_2()
                    .child(div().text_xs().text_color(rgb(MUTED)).child(root_label.clone()))
                    .child(div().text_sm().child(tr_message(locale, &detail)))
                    .child(rows)
                    .child(preview_body)
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, warning)))
                    .when_some(submit_error.borrow().clone(), |body,error| body.child(div().text_xs().text_color(rgb(AGENT_BLOCKED)).child(tr_message(locale, &error))))
                    .child(actions))
        });
        cx.notify();
    }
}
