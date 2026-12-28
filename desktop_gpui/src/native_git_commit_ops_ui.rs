//! Reviewed commit operations and immutable ZIP/TAR export.
//! A shared menu target carries the original Graph snapshot identity.
use super::*;
use std::{cell::{Cell, RefCell}, rc::Rc};

#[derive(Clone, Debug)]
pub(super) struct GraphCommitTarget {
    pub source: GitGraphArchiveSource,
    pub scope: Option<String>,
    /// Outer None means history did not verify an exact repository root.
    /// Some(None) is the workspace root; Some(Some(path)) is a nested root.
    repository: Option<Option<String>>,
    generation: u64,
    request: u64,
    pub subject: String,
    source_control_branch: Option<String>,
}

impl GraphCommitTarget {
    pub(super) fn commit(view: &Workbench, request: u64, oid: String, subject: String) -> Self {
        Self {
            source: GitGraphArchiveSource { commit_oid: oid, reference: None },
            scope: view.graph_scope(request),
            repository: view.graph_history(request).and_then(|history|history.repository_relative_root.clone()),
            generation: view.workspace_generation,
            request,
            subject,
            source_control_branch: None,
        }
    }

    fn source_control(view: &Workbench, branch: String) -> Self {
        Self {source:GitGraphArchiveSource{commit_oid:String::new(),reference:None},scope:view.git_scope(),repository:Some(view.git_scope()),generation:view.workspace_generation,request:view.git_action_request,subject:format!("refs/heads/{branch}"),source_control_branch:Some(branch)}
    }

    pub(super) fn request(&self) -> u64 { self.request }

    /// Some(None) is the workspace root, Some(Some(path)) a nested one.
    pub(super) fn reviewed_repository(&self) -> Option<Option<String>> { self.repository.clone() }

    /// Weaker than `current_in`: a refresh while a dialog is open is fine,
    /// because the repository checks the exact ref again before it changes.
    pub(super) fn same_repository(&self, view: &Workbench) -> bool {
        self.generation == view.workspace_generation && view.graph_scope(self.request) == self.scope
            && view.graph_history(self.request).is_some_and(|history| history.repository_relative_root == self.repository)
    }

    pub(super) fn current_in(&self, view: &Workbench) -> bool {
        if self.source_control_branch.is_some() {
            return self.generation == view.workspace_generation && self.request == view.git_action_request;
        }
        if self.generation != view.workspace_generation || !view.graph_request_live(self.request)
            || self.scope != view.graph_scope(self.request) {
            return false;
        }
        let Some(history) = view.graph_history(self.request) else { return false; };
        if self.repository.is_none() || history.repository_relative_root!=self.repository{return false;}
        match self.source.reference.as_ref() {
            Some((reference, expected)) => {
                if let Some(name) = reference.strip_prefix("refs/tags/") {
                    return history.tags.iter().any(|row| row.name == name && row.object_oid == *expected && row.oid == self.source.commit_oid);
                }
                let (name, remote) = if let Some(name) = reference.strip_prefix("refs/remotes/") { (name,true) }
                    else if let Some(name) = reference.strip_prefix("refs/heads/") { (name,false) }
                    else { return false; };
                history.branches.iter().any(|row| row.name == name && row.remote == remote && row.oid == *expected && row.oid == self.source.commit_oid)
            }
            None => history.commits.iter().any(|row| row.oid == self.source.commit_oid),
        }
    }

    fn archive_filename(&self) -> String {
        let name = self.source.reference.as_ref().map(|(reference,_)| reference
            .strip_prefix("refs/heads/").or_else(|| reference.strip_prefix("refs/remotes/"))
            .or_else(|| reference.strip_prefix("refs/tags/")).unwrap_or(reference))
            .unwrap_or("commit");
        let name: String = name.chars().take(70).map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch,'-'|'_'|'.') { ch } else { '-' }).collect();
        format!("alera-{}-{}.zip", name, self.source.commit_oid.chars().take(8).collect::<String>())
    }
}

impl Workbench {
    /// Review merging one local branch into the checked-out branch.
    pub(super) fn open_branch_merge_review(&mut self, branch: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_graph_commit_review(GraphCommitTarget::source_control(self,branch),GitGraphCommitOperation::Merge,window,cx);
    }

    pub(super) fn open_graph_commit_review(&mut self, target: GraphCommitTarget, operation: GitGraphCommitOperation, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) || self.git_action_busy || !target.current_in(self) { return; }
        let Some(repository)=target.repository.clone()else{return;};
        if self.editor_dirty(cx) {
            self.git_action_status = "Save unsaved editor buffers before reviewing a commit operation".into();
            cx.notify(); return;
        }
        let title = operation.label();
        let locale = self.settings_menu_locale;
        let current_branch = self.git_snapshot.as_ref().map(|snapshot| snapshot.branch.clone());
        let root = self.graph_repository_base(repository.as_deref()).to_path_buf();
        let source = target.source.clone();
        let branch = target.source_control_branch.clone();
        let preview_repository=repository.clone();
        let action_request = self.git_action_request;
        let armed = Rc::new(Cell::new(true));
        let result: Rc<RefCell<Option<Result<(GitGraphCommitPlan,GitGraphArchiveSource),String>>>> = Rc::new(RefCell::new(None));
        let completion = result.clone();
        let completion_armed = armed.clone();
        let completion_target = target.clone();
        cx.spawn(async move |owner, cx| {
            let review = cx.background_spawn(async move {
                let git = GitActions::open_reviewed_graph_repository(&root,preview_repository.as_deref())?;
                let source = if let Some(branch) = branch {git.graph_local_branch_source(&branch)?} else {source};
                git.validate_graph_source(&source)?;
                let plan=git.preview_graph_commit_operation(&source.commit_oid,operation)?;
                Ok((plan,source))
            }).await;
            owner.update(cx, |view,cx| {
                if completion_armed.get() {
                    let review = if completion_target.current_in(view) && view.git_action_request == action_request {
                        review
                    } else { Err("Git Graph changed; close and reopen the review".into()) };
                    *completion.borrow_mut() = Some(review);
                    cx.notify();
                }
            }).ok();
        }).detach();
        let owner = cx.entity().downgrade();
        window.open_dialog(cx,move |dialog,window,cx| {
            let current = owner.upgrade().is_some_and(|entity| {
                let view = entity.read(cx);
                armed.get() && target.current_in(view) && view.git_action_request == action_request && !view.git_action_busy
            });
            let reviewed = result.borrow().clone();
            let (detail, ready) = match &reviewed {
                Some(Ok((plan,_))) if current => {
                    let mut info = format!("Current: {} · {}\nTarget: {} · {}",
                        plan.head_ref.as_deref().and_then(|reference| reference.strip_prefix("refs/heads/")).unwrap_or("Detached HEAD"),
                        &plan.head_oid[..8], &plan.target_oid[..8], plan.target_subject);
                    if let Some(reset) = &plan.reset_guard {
                        info.push_str(&tr_message(locale, &format!("\n{} commit(s) in rewrite range", reset.removed_commits)));
                    }
                    if operation == GitGraphCommitOperation::Merge { info.push_str(&tr(locale, if plan.fast_forward { "\nFast-forward (no merge commit)." } else { "\nTwo-parent merge commit (conflict-free preview)." })); }
                    if matches!(operation,GitGraphCommitOperation::Drop | GitGraphCommitOperation::Rebase) {
                        info.push_str(&tr_message(locale, &format!("\n{} commit(s) will be replayed (oldest first).", plan.replay.len())));
                    }
                    if let Some(apply) = &plan.commit_apply {
                        info.push_str(&tr_message(locale, &format!("\n{} file(s) changed", apply.changed_paths.len())));
                        if apply.mainline != 0 {info.push_str(&tr_message(locale, &format!(" · Merge mainline parent {}",apply.mainline)));}
                    }
                    (info,true)
                }
                Some(Err(error)) => (error.clone(),false),
                _ if !current => ("Git Graph changed. Close and reopen this review.".into(),false),
                _ => ("Checking exact HEAD, worktree and history safety…".into(),false),
            };
            let warning = match operation {
                GitGraphCommitOperation::Checkout => "Detach HEAD at the selected commit. Local branch refs remain unchanged. A recovery ref will retain the previous HEAD.",
                GitGraphCommitOperation::HardReset => "Reset the current local branch, index and tracked files to the reviewed ancestor. Requires a clean worktree; known published commits and protected branches are refused. A recovery ref retains the original tip.",
                GitGraphCommitOperation::Drop => "Remove this commit and replay later linear commits in memory. Conflicts abort before moving HEAD or files. Requires a clean worktree and no known published rewrite. Original tip retained by a recovery ref.",
                GitGraphCommitOperation::Merge => "Merge the exact reviewed commit into the current local branch. Requires a clean worktree. Conflicts are refused before changing files or refs; no history is discarded.",
                GitGraphCommitOperation::Rebase => "Replay unpublished linear commits onto the exact target. Conflicts abort before changing refs, index or files. Known published commits and protected branches are refused; original tip retained.",
                GitGraphCommitOperation::SoftReset => "Move the current branch to the reviewed ancestor. Index and working files remain unchanged. Known published commits and protected branches are refused; original tip retained.",
                GitGraphCommitOperation::MixedReset => "Move the current branch and index to the reviewed ancestor. Working files remain unchanged. Known published commits and protected branches are refused; original tip retained.",
                GitGraphCommitOperation::Apply { kind: GitCommitApplyKind::CherryPick, .. } => "Apply the selected commit's reviewed changes to the current branch as a new commit. Original author retained; conflicts are refused before writes.",
                GitGraphCommitOperation::Apply { kind: GitCommitApplyKind::Revert, .. } => "Create a new commit that reverses the selected commit's reviewed changes. Existing history stays intact; conflicts are refused before writes.",
            };
            let reviewed_oid=reviewed.as_ref().and_then(|result|result.as_ref().ok()).map(|(_,source)|source.commit_oid.clone()).unwrap_or_else(||if target.source.commit_oid.is_empty(){tr(locale, "Resolving local branch...")}else{target.source.commit_oid.clone()});
            let reviewed_rows = reviewed.as_ref().and_then(|result|result.as_ref().ok()).map(|(plan,_)| {
                if let Some(apply) = &plan.commit_apply { apply.changed_paths.clone() }
                else { plan.replay.iter().zip(&plan.replay_subjects).map(|(oid,subject)|format!("{} · {subject}",&oid[..8])).collect::<Vec<_>>() }
            }).unwrap_or_default();
            let is_merge_conflict = operation == GitGraphCommitOperation::Merge
                && current
                && matches!(&reviewed, Some(Err(error)) if error.starts_with("Merge conflicts;"));
            let submit_owner = owner.clone();
            let submit_target = target.clone();
            let submit_repository=repository.clone();
            let submit_armed = armed.clone();
            let resolve_owner = owner.clone();
            let resolve_target = target.clone();
            let resolve_armed = armed.clone();
            let resolve_branch = current_branch.clone();
            let cancel_armed = armed.clone();
            let close_armed = armed.clone();
            let footer_cancel = armed.clone();
            let width = (f32::from(window.viewport_size().width)-48.).clamp(280.,560.);
            dialog.title(tr(locale, title)).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move |_,_,_|{cancel_armed.set(false);true})
                .on_close(move |_,_,_|close_armed.set(false))
                .child(div().flex().flex_col().gap_3().p_2()
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!("Repository: {}",repository.as_deref().unwrap_or(&tr(locale, "Workspace root"))))))
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(target.subject.clone()))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(reviewed_oid))
                    .child(div().text_sm().child(tr_message(locale, &detail)))
                    .when(!reviewed_rows.is_empty(),|body|body.child(div().id("graph-reviewed-items").max_h(px(160.)).overflow_y_scroll().flex().flex_col().gap_1()
                        .children(reviewed_rows.into_iter().enumerate().map(|(index,row)|div().id(("graph-reviewed-item",index)).text_xs().text_color(rgb(MUTED)).child(row)))))
                    .child(div().text_sm().child(if is_merge_conflict {
                        alera_gpui_desktop::native_i18n::tr(locale, "Click to start the merge and automatically open the conflict resolver.")
                    } else {
                        tr(locale, warning)
                    }))
                    .child(div().flex().items_center().justify_end().gap_2()
                        .child(native_components::graph_review_action("commit-cancel",true,native_components::action_button("graph-commit-review-cancel",tr(locale, "Cancel"),false,false)
                            .on_click(move |_,window,cx|{footer_cancel.set(false);window.close_dialog(cx);})))
                        .when(is_merge_conflict, |actions| {
                            actions.child(native_components::graph_review_action(
                                "merge-start-resolve",
                                true,
                                native_components::action_button(
                                    "graph-merge-start-resolve",
                                    alera_gpui_desktop::native_i18n::tr(locale, "Start Merge & Resolve Conflicts"),
                                    true,
                                    false,
                                )
                                .on_click(move |_, window, cx| {
                                    if !resolve_armed.replace(false) { return; }
                                    let reference = resolve_target
                                        .source_control_branch
                                        .clone()
                                        .unwrap_or_else(|| resolve_target.source.commit_oid.clone());
                                    let source_label = resolve_target
                                        .source_control_branch
                                        .clone()
                                        .unwrap_or_else(|| resolve_target.subject.clone());
                                    let target_branch = resolve_branch.clone();
                                    let owner = resolve_owner.clone();
                                    window.close_dialog(cx);
                                    window.defer(cx, move |window, cx| {
                                        let _ = owner.update(cx, |view, cx| {
                                            view.start_merge_and_open_conflicts(
                                                reference,
                                                source_label,
                                                target_branch,
                                                window,
                                                cx,
                                            );
                                        });
                                    });
                                }),
                            ))
                        })
                        .when(!is_merge_conflict, |actions| {
                            actions.child(native_components::graph_review_action("commit-confirm",ready,native_components::action_button("graph-commit-review-confirm",title,!matches!(operation,GitGraphCommitOperation::HardReset | GitGraphCommitOperation::SoftReset | GitGraphCommitOperation::MixedReset | GitGraphCommitOperation::Drop | GitGraphCommitOperation::Rebase),matches!(operation,GitGraphCommitOperation::HardReset | GitGraphCommitOperation::SoftReset | GitGraphCommitOperation::MixedReset | GitGraphCommitOperation::Drop | GitGraphCommitOperation::Rebase))
                                .on_click(move |_,window,cx|{
                                    if !ready || !submit_armed.replace(false) {return;}
                                    let Some(Ok((plan,source))) = reviewed.clone() else {return;};
                                    let _ = submit_owner.update(cx,|view,cx|{
                                        if view.git_action_request != action_request || view.git_action_busy || !submit_target.current_in(view) {
                                            view.git_action_status = "Reviewed commit or workspace changed; refresh Graph".into();cx.notify();return;
                                        }
                                        view.run_git_action(GitUiAction::ApplyGraphCommit{repository:submit_repository.clone(),plan,source},cx);
                                    });
                                    window.close_dialog(cx);
                                })))
                        })))
        });
        cx.notify();
    }

    pub(super) fn begin_graph_archive(&mut self, target: GraphCommitTarget, cx: &mut Context<Self>) {
        if self.git_action_busy || !target.current_in(self) { return; }
        let generation = self.workspace_generation;
        let request = self.git_action_request;
        let root = self.model.root().to_path_buf();
        let selection = cx.prompt_for_new_path(&root,Some(&target.archive_filename()));
        cx.spawn(async move |view,cx| {
            let result = selection.await;
            view.update(cx,|view,cx|{
                if view.workspace_generation != generation || view.git_action_request != request || view.git_action_busy || !target.current_in(view) {
                    view.git_action_status = "Archive source changed; reopen the Graph menu".into();cx.notify();return;
                }
                match result {
                    Ok(Ok(Some(output))) => {
                        view.git_action_request = view.git_action_request.wrapping_add(1);
                        let ticket = view.git_action_request;
                        view.git_action_busy = true;
                        view.git_action_status = "Exporting immutable committed archive…".into();
                        cx.spawn(async move |view,cx|{
                            let result = cx.background_spawn(async move {
                                let root = alera_gpui_desktop::git_branch_compare::range_comparison_root(&root,target.scope.as_deref())?;
                                GitActions::open(&root)?.create_graph_archive(&target.source,&output)
                            }).await;
                            view.update(cx,|view,cx|{
                                if view.workspace_generation != generation || view.git_action_request != ticket {return;}
                                view.git_action_busy = false;
                                view.git_action_status = match result {
                                    Ok(message) => message,
                                    Err(error) => format!("Archive refused: {error}"),
                                };
                                view.model.set_status(view.git_action_status.clone());
                                cx.notify();
                            }).ok();
                        }).detach();
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => view.git_action_status = format!("Archive picker failed: {error}"),
                    Err(error) => view.git_action_status = format!("Archive picker cancelled: {error}"),
                }
                cx.notify();
            }).ok();
        }).detach();
    }
}


impl Workbench {
    /// One Kit form for the Graph's named mutations. Inputs are created only
    /// when opening the modal; no abandoned draft remains in Source Control.
    #[cfg_attr(not(all(feature = "workbench-graph-smoke", debug_assertions)), allow(dead_code))]
    pub(super) fn open_graph_named_dialog(&mut self, target: GraphCommitTarget, operation: GitGraphNamedOperation, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        if window.has_active_dialog(cx) || self.git_action_busy || !target.current_in(self) { return; }
        let Some(repository) = self.git_history.as_ref().and_then(|history| history.repository_relative_root.clone()) else {
            self.model.set_status("Cannot verify Graph repository; refresh history");
            cx.notify();
            return;
        };
        if (target.scope.is_some() || repository.is_some()) && !operation.allows_scoped_creation() { return; }
        let title = operation.label();
        let repository_label = repository.as_deref().map_or_else(|| tr(locale, "Workspace root"), str::to_owned);
        let original = if matches!(operation,GitGraphNamedOperation::Rename { .. }) {
            target.source.reference.as_ref().and_then(|(reference,_)|reference.strip_prefix("refs/heads/")).map(str::to_owned)
        } else { None };
        if matches!(operation,GitGraphNamedOperation::Rename { .. }) && original.is_none() { return; }
        let name = cx.new(|cx|QuickOpenInput::with_placeholder("New reference name…",cx));
        if let Some(original) = &original { name.update(cx,|input,cx|input.set_query(original,cx)); }
        let message = if matches!(operation,GitGraphNamedOperation::AnnotatedTag { .. }) {
            Some(cx.new(|cx|QuickOpenInput::git_commit_message(cx)))
        } else {None};
        cx.observe(&name,|_: &mut Workbench,_,cx|cx.notify()).detach();
        if let Some(message) = &message {cx.observe(message,|_: &mut Workbench,_,cx|cx.notify()).detach();}
        let owner = cx.entity().downgrade();
        let request = self.git_action_request;
        let armed = Rc::new(Cell::new(true));
        let first_focus = Cell::new(true);
        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
        let last_trace = RefCell::new(String::new());
        window.open_dialog(cx,move |dialog,window,cx|{
            if first_focus.replace(false) {window.focus(&name.read(cx).focus_handle(cx),cx);}
            let value = name.read(cx).query().to_owned();
            let annotation = message.as_ref().map(|input|input.read(cx).query().to_owned()).unwrap_or_default();
            let current = owner.upgrade().is_some_and(|entity|{
                let view = entity.read(cx);
                armed.get() && !view.git_action_busy && view.git_action_request == request && target.current_in(view)
                    && view.git_history.as_ref().and_then(|history|history.repository_relative_root.as_ref()) == Some(&repository)
            });
            let valid = operation.valid_name(&value) && original.as_deref() != Some(value.as_str())
                && (message.is_none() || (!annotation.trim().is_empty() && annotation.len() <= 4096));
            let exists = owner.upgrade().is_some_and(|entity|{
                let view = entity.read(cx);
                view.git_history.as_ref().is_some_and(|history|{
                    if matches!(operation,GitGraphNamedOperation::LightweightTag | GitGraphNamedOperation::AnnotatedTag { .. }) {
                        history.tags.iter().any(|tag|tag.name == value)
                    } else {
                        history.branches.iter().any(|branch|!branch.remote && branch.name == value)
                    }
                })
            });
            let detail = match &operation {
                GitGraphNamedOperation::Rename { .. } => "Rename the exact local branch. Its commit and upstream are preserved. The shared favorite follows its new name when Host synchronization succeeds.",
                GitGraphNamedOperation::Worktree => "Create a new branch and managed Worktree from the reviewed commit. The current checkout and unsaved editor buffers stay unchanged.",
                GitGraphNamedOperation::AnnotatedTag { .. } => "Create an annotated tag with your Git identity and message. It is not pushed to a remote.",
                GitGraphNamedOperation::Branch => "Create a local branch pointing to this commit without switching branches.",
                GitGraphNamedOperation::LightweightTag => "Create a lightweight tag pointing to this commit, without checkout or push.",
            };
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            if repository.is_some() && std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1") {
                let trace = format!("{title}: value={value:?}, current={current}, valid={valid}, exists={exists}, focused={}",name.read(cx).focus_handle(cx).is_focused(window));
                if *last_trace.borrow()!=trace {
                    println!("SCOPED_NAMED_REVIEW {trace}");
                    *last_trace.borrow_mut()=trace;
                }
            }
            let input = div().relative().w_full().child(name.clone());
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            let input = input.when(std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"), |input|input.child(
                gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
                    crate::native_git_graph_workbench_smoke::record_graph_subject("graph-named-input".into(),bounds);
                }).absolute().inset_0()
            ));
            let validation = if !current {"Graph context changed. Close and reopen this dialog."}
                else if exists {"Name already exists. Choose a different name."}
                else if !valid {"Enter a valid new name and any required annotation."}
                else {"Ready to confirm. Existing references are never overwritten."};
            let cancel_armed = armed.clone();
            let close_armed = armed.clone();
            let footer_cancel = armed.clone();
            let submit_armed = armed.clone();
            let submit_owner = owner.clone();
            let submit_target = target.clone();
            let submit_repository = repository.clone();
            let submit_name = name.clone();
            let submit_message = message.clone();
            let submit_operation = operation.clone();
            let cancel_name = name.clone();
            let cancel_message = message.clone();
            let footer_name=name.clone();
            let footer_message=message.clone();
            let width = (f32::from(window.viewport_size().width)-48.).clamp(280.,540.);
            dialog.title(tr(locale, title)).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_,_,_|false)
                .on_cancel(move |_,window,cx|{
                    if !cancel_name.update(cx,|input,cx|input.form_action_ready(window,cx)) ||
                        cancel_message.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx))) {return false;}
                    cancel_armed.set(false);true
                })
                .on_close(move |_,_,_|close_armed.set(false))
                .child(div().id("graph-named-dialog").flex().flex_col().gap_3().p_2()
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(target.subject.clone()))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(target.source.commit_oid.clone()))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &format!("Repository: {repository_label}"))))
                    .child(div().text_sm().child(tr_message(locale, &detail)))
                    .child(div().flex().flex_col().gap_1()
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Name")))
                        .child(input))
                    .when_some(message.clone(),|body,message|body.child(div().flex().flex_col().gap_1()
                        .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Tag annotation (up to 4096 bytes)")))
                        .child(message)))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, validation)))
                    .child(div().flex().justify_end().gap_2()
                        .child(native_components::graph_review_action("named-cancel",true,native_components::action_button("graph-named-cancel",tr(locale, "Cancel"),false,false)
                            .on_click(move |_,window,cx|{
                                if !footer_name.update(cx,|input,cx|input.form_action_ready(window,cx)) ||
                                    footer_message.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx))){return;}
                                footer_cancel.set(false);window.close_dialog(cx);
                            })))
                        .child(native_components::graph_review_action("named-confirm",current && valid && !exists,native_components::action_button("graph-named-confirm",title,true,false)
                            .on_click(move |_,window,cx|{
                                if !current || !valid || exists || !submit_armed.get() || !submit_name.update(cx,|input,cx|input.form_action_ready(window,cx))
                                    || submit_message.as_ref().is_some_and(|input|!input.update(cx,|input,cx|input.form_action_ready(window,cx))) {return;}
                                // A queued click may not submit a different IME
                                // value than the one displayed at review time.
                                if submit_name.read(cx).query() != value ||
                                    submit_message.as_ref().is_some_and(|input|input.read(cx).query()!=annotation) {return;}
                                let op = match &submit_operation {
                                    GitGraphNamedOperation::AnnotatedTag { .. } => GitGraphNamedOperation::AnnotatedTag {message:annotation.clone()},
                                    other => other.clone(),
                                };
                                if !op.valid_name(&value) || !submit_armed.replace(false) {return;}
                                let _ = submit_owner.update(cx,|view,cx|{
                                    if view.git_action_request != request || view.git_action_busy || !submit_target.current_in(view)
                                        || view.git_history.as_ref().and_then(|history|history.repository_relative_root.as_ref()) != Some(&submit_repository) {
                                        view.git_action_status = "Reviewed source or repository changed; refresh Graph".into();cx.notify();return;
                                    }
                                    view.run_git_action(GitUiAction::GraphNamed {repository:submit_repository.clone(),source:submit_target.source.clone(),operation:op,name:value.clone()},cx);
                                });
                                window.close_dialog(cx);
                            })))))
        });
        cx.notify();
    }
}
